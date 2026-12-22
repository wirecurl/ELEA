#!/usr/bin/env python3
"""Writes the tiny stand-in for SigLIP 2 that the tests use, to crates/ml/testdata.

It has the inputs, outputs and tokenizer pipeline of the real model with 8-dimensional embeddings that are easy to
reason about: a photo embeds as its mean red, green and blue in the first three dimensions; a text as the sum of its
words, where "red", "green" and "blue" point along those dimensions, every other known word along the fourth and
unknown words along the fifth. So "red" finds red photos best, orange ones less, and "dog" or "rot" nothing.

    python3 -m venv venv && venv/bin/pip install onnx==1.24.0 tokenizers==0.23.3 numpy
    venv/bin/python -I scripts/ml-test-model.py
"""

import json
from pathlib import Path

import numpy
import onnx
from onnx import TensorProto, helper, numpy_helper
from tokenizers import Tokenizer, models, normalizers, pre_tokenizers, processors

OUT = Path(__file__).resolve().parent.parent / "crates" / "ml" / "testdata"
DIMENSIONS = 8
SPECIALS = ["<pad>", "<eos>", "<bos>", "<unk>"]
COLOURS = {"red": 0, "green": 1, "blue": 2}
WORDS = ["red", "green", "blue", "dog", "beach", "sunset", "snow", "mountains", "cake", "on", "the", "a", "in"]
OPSET = [helper.make_opsetid("", 18)]
# The IR version ONNX Runtime 1.31 reads.
IR_VERSION = 10


def tokenizer():
    """A BPE tokenizer built like Gemma's in SigLIP 2, which knows the test words whole: spaces become "▁", and every
    text ends with <eos>. Longer words merge first, so a short word never takes letters from a longer one."""
    vocabulary = {token: index for index, token in enumerate(SPECIALS + ["\u2581"])}
    merges = []
    for word in sorted(WORDS, key=lambda word: (-len(word), word)):
        for letter in word:
            vocabulary.setdefault(letter, len(vocabulary))
        for end in range(2, len(word) + 1):
            if word[:end] not in vocabulary:
                merges.append((word[: end - 1], word[end - 1]))
                vocabulary[word[:end]] = len(vocabulary)
    built = Tokenizer(models.BPE(vocabulary, merges, unk_token="<unk>"))
    built.add_special_tokens(SPECIALS)
    built.normalizer = normalizers.Replace(" ", "\u2581")
    built.pre_tokenizer = pre_tokenizers.Split(" ", "merged_with_previous")
    built.post_processor = processors.TemplateProcessing(single="$A <eos>", special_tokens=[("<eos>", 1)])
    for word in WORDS:
        assert built.encode(word).tokens == [word, "<eos>"], word
    return built


def textual(vocabulary):
    """Sums the rows of the tokens: a colour word along its dimension, another test word along the fourth, letters of
    unknown words and <unk> along the fifth."""
    table = numpy.zeros((len(vocabulary), DIMENSIONS), numpy.float32)
    for token, index in vocabulary.items():
        word = token.replace("▁", "")
        if word in COLOURS:
            table[index, COLOURS[word]] = 1
        elif word in WORDS:
            table[index, 3] = 1
        elif token not in SPECIALS[:3] and word:
            table[index, 4] = 1
    graph = helper.make_graph(
        [
            helper.make_node("Gather", ["table", "text"], ["rows"]),
            helper.make_node("ReduceSum", ["rows", "axis"], ["text_embedding"], keepdims=0),
        ],
        "textual",
        [helper.make_tensor_value_info("text", TensorProto.INT64, ["batch", 64])],
        [helper.make_tensor_value_info("text_embedding", TensorProto.FLOAT, ["batch", DIMENSIONS])],
        [numpy_helper.from_array(table, "table"), numpy_helper.from_array(numpy.array([1], numpy.int64), "axis")],
    )
    return helper.make_model(graph, opset_imports=OPSET, ir_version=IR_VERSION)


def visual():
    """Maps the mean of each channel from [-1, 1] to [0, 1], into the first three dimensions."""
    weights = numpy.zeros((3, DIMENSIONS), numpy.float32)
    weights[0, 0] = weights[1, 1] = weights[2, 2] = 1
    graph = helper.make_graph(
        [
            helper.make_node("ReduceMean", ["image", "axes"], ["means"], keepdims=0),
            helper.make_node("Add", ["means", "one"], ["shifted"]),
            helper.make_node("Mul", ["shifted", "half"], ["channels"]),
            helper.make_node("MatMul", ["channels", "weights"], ["image_embedding"]),
        ],
        "visual",
        [helper.make_tensor_value_info("image", TensorProto.FLOAT, ["batch", 3, 224, 224])],
        [helper.make_tensor_value_info("image_embedding", TensorProto.FLOAT, ["batch", DIMENSIONS])],
        [
            numpy_helper.from_array(numpy.array([2, 3], numpy.int64), "axes"),
            numpy_helper.from_array(numpy.array(1, numpy.float32), "one"),
            numpy_helper.from_array(numpy.array(0.5, numpy.float32), "half"),
            numpy_helper.from_array(weights, "weights"),
        ],
    )
    return helper.make_model(graph, opset_imports=OPSET, ir_version=IR_VERSION)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    built = tokenizer()
    built.save(str(OUT / "tokenizer.json"))
    vocabulary = json.loads((OUT / "tokenizer.json").read_text())["model"]["vocab"]
    for name, model in [("textual.onnx", textual(vocabulary)), ("visual.onnx", visual())]:
        onnx.checker.check_model(model, full_check=True)
        onnx.save(model, OUT / name)


if __name__ == "__main__":
    main()
