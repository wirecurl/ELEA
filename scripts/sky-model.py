#!/usr/bin/env python3
"""Makes the recipe by which the server builds the model that tells what is where in a photo, and checks what comes of it.

The model is EoMT-S for the classes of COCO, as its authors publish it for transformers. It finds where the sky of a photo
may be. ONNX Runtime does not read the published file, but all weights are pieces of it: the server downloads that file
and joins the pieces as crates/server/src/subjects/eomt-small.recipe says, which has the graph and nothing else.

    python3 -m venv venv && venv/bin/pip install torch==2.16.0 transformers==5.27.1 onnx==1.24.0 onnxscript==0.7.2 \\
        onnxruntime==1.32.0 safetensors==0.8.0 numpy==2.6.0
    venv/bin/python scripts/sky-model.py <directory with config.json and model.safetensors> <built.onnx>

writes the recipe and the model, prints the sizes and hashes that belong into crates/server/src/subjects/sky.rs, and fails
when the model answers noise differently than the published one does in PyTorch. Both files are those of
https://huggingface.co/tue-mps/coco_panoptic_eomt_small_640_2x at the commit named there.
"""

import hashlib
import os
import sys
from pathlib import Path

# ONNX Runtime reports to Microsoft unless this is set before it is imported.
os.environ["ORT_DISABLE_TELEMETRY"] = "1"
# The published files are on the disk.
os.environ["HF_HUB_OFFLINE"] = "1"

import numpy
import onnx
import torch
from onnx import helper, numpy_helper
from recipes import encoded
from safetensors.numpy import load
from transformers import EomtForUniversalSegmentation

RECIPE = Path(__file__).resolve().parent.parent / "crates" / "server" / "src" / "subjects" / "eomt-small.recipe"
PUBLISHED = "516b0b23acace639cc27739593881dda1c0010b3bec06aae138b615717fb8855"
SIDE = 640
OPSET = 20
# Weights of at least this many bytes come from the published file. What is smaller is factors.
LARGE = 256
# As far as an answer may be apart, of numbers up to some tens.
TOLERANCE = 0.001


class Answers(torch.nn.Module):
    """The model as the server asks it: how likely each thing it found is of each class, and where it is."""

    def __init__(self, directory: Path) -> None:
        super().__init__()
        self.model = EomtForUniversalSegmentation.from_pretrained(directory).eval()
        # The exporter takes what depends on a buffer for something to decide anew for every photo.
        probabilities = self.model.attn_mask_probs.tolist()
        del self.model._buffers["attn_mask_probs"]
        self.model.attn_mask_probs = probabilities

    def forward(self, photo: torch.Tensor) -> tuple[torch.Tensor, torch.Tensor]:
        answer = self.model(pixel_values=photo)
        return answer.class_queries_logits.softmax(-1), answer.masks_queries_logits


def exported(model: Answers, target: Path) -> onnx.ModelProto:
    photo = torch.zeros(1, 3, SIDE, SIDE)
    names = {"input_names": ["photo"], "output_names": ["classes", "masks"]}
    torch.onnx.export(model, (photo,), target, **names, opset_version=OPSET, dynamo=True, external_data=False)
    return onnx.load(target)


def bare(model: onnx.ModelProto, published: bytes) -> onnx.ModelProto:
    """The graph without what the exporter notes about it, which includes paths of this machine, and with each weight as the
    published file has it."""
    graph = model.graph
    weights = [value for value in load(published).values() if value.nbytes >= LARGE]
    there = {value.tobytes() for value in weights}
    turned = {value.T.tobytes(): value for value in weights if value.ndim == 2}
    tensors, turns = [], []
    for tensor in graph.initializer:
        value = numpy_helper.to_array(tensor)
        data = value.tobytes()
        if value.dtype == numpy.float32 and value.nbytes >= LARGE and data not in there:
            # The exporter turned a matrix. ONNX Runtime does that as well when it loads the model.
            tensors.append(numpy_helper.from_array(turned[data], f"{tensor.name}/turned"))
            turns.append(helper.make_node("Transpose", [f"{tensor.name}/turned"], [tensor.name], perm=[1, 0]))
        else:
            tensors.append(numpy_helper.from_array(value, tensor.name))
    nodes = [*turns, *graph.node]
    short: dict[str, str] = {name: name for value in (*graph.input, *graph.output) for name in (value.name,)}
    for node in nodes:
        for names in (node.input, node.output):
            for index, name in enumerate(names):
                if name:
                    names[index] = short.setdefault(name, f"v{len(short)}")
        for field in ("name", "doc_string", "metadata_props"):
            node.ClearField(field)
    for tensor in tensors:
        tensor.name = short[tensor.name]
    named = [helper.make_tensor_value_info(value.name, 1, [side.dim_value for side in value.type.tensor_type.shape.dim])
             for value in (*graph.input, *graph.output)]  # fmt: skip
    plain = helper.make_graph(nodes, "eomt-small", named[:1], named[1:], tensors)
    built = helper.make_model(plain, opset_imports=[helper.make_opsetid("", OPSET)], ir_version=10)
    onnx.checker.check_model(built)
    return built


def pieces(published: bytes, model: onnx.ModelProto, built: bytes) -> list[tuple[int, int] | bytes]:
    """What to join to get `built`: where a piece of `published` begins and how long it is, or bytes."""
    joined: list[tuple[int, int] | bytes] = []
    done = 0
    for tensor in model.graph.initializer:
        if tensor.data_type != onnx.TensorProto.FLOAT or len(tensor.raw_data) < LARGE:
            continue
        start = built.index(tensor.raw_data, done)
        joined += [built[done:start], (published.index(tensor.raw_data), len(tensor.raw_data))]
        done = start + len(tensor.raw_data)
    return [*joined, built[done:]]


def apart(model: Answers, built: Path) -> float:
    """How far the answers of the two are apart at most."""
    import onnxruntime

    photo = numpy.random.default_rng(1).normal(size=(1, 3, SIDE, SIDE)).astype(numpy.float32)
    with torch.inference_mode():
        expected = [value.numpy() for value in model(torch.from_numpy(photo))]
    session = onnxruntime.InferenceSession(str(built), providers=["CPUExecutionProvider"])
    answers = session.run(None, {"photo": photo})
    return max(float(numpy.abs(one - other).max()) for one, other in zip(expected, answers, strict=True))


def main() -> None:
    directory, target = map(Path, sys.argv[1:])
    published = (directory / "model.safetensors").read_bytes()
    if hashlib.sha256(published).hexdigest() != PUBLISHED:
        sys.exit(f"{directory} does not hold the published model")
    answers = Answers(directory)
    model = bare(exported(answers, target), published)
    built = model.SerializeToString(deterministic=True)
    joined = pieces(published, model, built)
    if b"".join(piece if isinstance(piece, bytes) else published[piece[0] : sum(piece)] for piece in joined) != built:
        sys.exit("the pieces do not make the model")
    target.write_bytes(built)
    RECIPE.write_bytes(encoded(joined))
    for path, data in ((target, built), (RECIPE, RECIPE.read_bytes())):
        print(f"{path.name}: {len(data)} bytes, SHA-256 {hashlib.sha256(data).hexdigest()}")
    if (difference := apart(answers, target)) > TOLERANCE:
        sys.exit(f"the answers are up to {difference} apart")


if __name__ == "__main__":
    main()
