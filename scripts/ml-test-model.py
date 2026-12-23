#!/usr/bin/env python3
"""Writes the tiny stand-ins for the models that the tests use, to crates/ml/testdata.

The one for SigLIP 2 has the inputs, outputs and tokenizer pipeline of the real model with 8-dimensional embeddings that are easy to
reason about: a photo embeds as its mean red, green and blue in the first three dimensions; a text as the sum of its
words, where "red", "green" and "blue" point along those dimensions, every other known word along the fourth and
unknown words along the fifth. So "red" finds red photos best, orange ones less, and "dog" or "rot" nothing.

Those for faces have the inputs and outputs of InsightFace's SCRFD and ArcFace models. A face is a bright square of
64 pixels on black in a photo of at most 640 pixels, with its corners on multiples of 32 and nothing beside it. It
embeds as its colour from -1 to 1 in the first three dimensions, so red and orange are alike (0.82), red and yellow
hardly (0.33) and red and green not at all (-0.33).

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
# The square ArcFace takes, and where in it the eyes, the nose and the corners of the mouth lie.
FACE = 112
LANDMARKS = [[38.2946, 51.6963], [73.5318, 51.5014], [56.0252, 71.7366], [41.5493, 92.3655], [70.7299, 92.2041]]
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


def constant(name, values, dtype=numpy.float32):
    return numpy_helper.from_array(numpy.array(values, dtype), name)


def detector():
    """Scores each anchor of stride 32 by how much brighter the 64 pixels around it are than the 128 around those, and
    finds nothing at the other strides. The box and the landmarks are those of a face that fills the 64 pixels."""
    landmarks = (numpy.array(LANDMARKS) / FACE - 0.5) * 2
    nodes = [
        helper.make_node("ReduceMax", ["input.1", "channels"], ["brightest"], keepdims=1),
        helper.make_node("Add", ["brightest", "one"], ["shifted"]),
        helper.make_node("Mul", ["shifted", "half"], ["light"]),
        helper.make_node("Shape", ["input.1"], ["size"], start=2),
    ]
    for name, side in [("inner", 64), ("outer", 128)]:
        nodes.append(
            helper.make_node(
                "AveragePool",
                ["light"],
                [name],
                kernel_shape=[side, side],
                strides=[32, 32],
                pads=[side // 2] * 4,
                count_include_pad=1,
            )
        )
    nodes += [
        # The ring is what the outer square covers beyond the inner one, three quarters of it.
        helper.make_node("Sub", ["inner", "outer"], ["difference"]),
        helper.make_node("Mul", ["difference", "gain"], ["contrast"]),
        helper.make_node("Div", ["size", "stride"], ["cells"]),
        # One anchor per cell at its top left corner; the pools answer for the far edges too.
        helper.make_node("Slice", ["contrast", "origin", "cells", "sides"], ["anchors"]),
        helper.make_node("Relu", ["anchors"], ["lit"]),
        helper.make_node("Reshape", ["lit", "column"], ["firsts"]),
        helper.make_node("Mul", ["firsts", "first"], ["pairs"]),
        helper.make_node("Reshape", ["pairs", "column"], ["scores32"]),
        helper.make_node("Mul", ["scores32", "none"], ["zeros"]),
        helper.make_node("Add", ["zeros", "box"], ["boxes32"]),
        helper.make_node("Add", ["zeros", "points"], ["landmarks32"]),
        helper.make_node("Slice", ["zeros", "start", "start", "start"], ["scores8"]),
        helper.make_node("Slice", ["boxes32", "start", "start", "start"], ["boxes8"]),
        helper.make_node("Slice", ["landmarks32", "start", "start", "start"], ["landmarks8"]),
    ]
    nodes += [helper.make_node("Identity", [f"{kind}8"], [f"{kind}16"]) for kind in ["scores", "boxes", "landmarks"]]
    graph = helper.make_graph(
        nodes,
        "detector",
        [helper.make_tensor_value_info("input.1", TensorProto.FLOAT, [1, 3, "height", "width"])],
        [
            helper.make_tensor_value_info(f"{kind}{stride}", TensorProto.FLOAT, [f"anchors{stride}", columns])
            for kind, columns in [("scores", 1), ("boxes", 4), ("landmarks", 10)]
            for stride in [8, 16, 32]
        ],
        [
            constant("channels", [1], numpy.int64),
            constant("one", 1),
            constant("half", 0.5),
            constant("gain", 0.8 * 4 / 3),
            constant("stride", [32, 32], numpy.int64),
            constant("origin", [0, 0], numpy.int64),
            constant("sides", [2, 3], numpy.int64),
            constant("start", [0], numpy.int64),
            constant("column", [-1, 1], numpy.int64),
            constant("first", [[1, 0]]),
            constant("none", 0),
            constant("box", [[1, 1, 1, 1]]),
            constant("points", landmarks.reshape(1, 10)),
        ],
    )
    return helper.make_model(graph, opset_imports=OPSET, ir_version=IR_VERSION)


def recogniser():
    """Maps the mean of each channel into the first three dimensions, with the length embeddings of clear faces have."""
    weights = numpy.zeros((3, DIMENSIONS), numpy.float32)
    weights[0, 0] = weights[1, 1] = weights[2, 2] = 12
    graph = helper.make_graph(
        [
            helper.make_node("ReduceMean", ["input.1", "axes"], ["means"], keepdims=0),
            helper.make_node("MatMul", ["means", "weights"], ["embedding"]),
        ],
        "recogniser",
        [helper.make_tensor_value_info("input.1", TensorProto.FLOAT, ["batch", 3, FACE, FACE])],
        [helper.make_tensor_value_info("embedding", TensorProto.FLOAT, ["batch", DIMENSIONS])],
        [constant("axes", [2, 3], numpy.int64), numpy_helper.from_array(weights, "weights")],
    )
    return helper.make_model(graph, opset_imports=OPSET, ir_version=IR_VERSION)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    built = tokenizer()
    built.save(str(OUT / "tokenizer.json"))
    vocabulary = json.loads((OUT / "tokenizer.json").read_text())["model"]["vocab"]
    for name, model in [
        ("textual.onnx", textual(vocabulary)),
        ("visual.onnx", visual()),
        ("detector.onnx", detector()),
        ("recogniser.onnx", recogniser()),
    ]:
        onnx.checker.check_model(model, full_check=True)
        onnx.save(model, OUT / name)


if __name__ == "__main__":
    main()
