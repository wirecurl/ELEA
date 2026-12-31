#!/usr/bin/env python3
"""Makes the recipe by which the server builds the model that finds subjects, and checks what comes of it.

The model is BiRefNet lite as its author publishes it. Its export takes every deformable convolution apart into hundreds
of nodes and needs 6 GB of memory. Built anew it uses the DeformConv of ONNX, those with 7 x 7 weights row by row, and
needs 1.4 GB for the same result. All of its weights are pieces of the published file, so the server downloads that one
and joins the pieces as crates/server/src/subjects/birefnet-lite.recipe says.

    python3 -m venv venv && venv/bin/pip install onnx==1.24.0 onnxruntime==1.31.0 numpy==2.5.5
    venv/bin/python -I scripts/subject-model.py <published.onnx> <built.onnx>

writes the recipe and the model, prints the sizes and hashes that belong into crates/server/src/subjects/mod.rs, and
fails when the two models answer noise differently. Comparing them takes 7 GB of memory; `--no-comparison` leaves it out.

A recipe is a list of pieces, each beginning with a number: twice the length of the piece, plus one when its bytes
follow. Other pieces are of the published file, and a second number says where: how far behind the end of the last such
piece, twice that, or before it, twice that less one. Numbers are in LEB128.
"""

import hashlib
import os
import sys
from pathlib import Path

# ONNX Runtime reports to Microsoft unless this is set before it is imported.
os.environ["ORT_DISABLE_TELEMETRY"] = "1"

import numpy
import onnx
from onnx import helper, numpy_helper

RECIPE = Path(__file__).resolve().parent.parent / "crates" / "server" / "src" / "subjects" / "birefnet-lite.recipe"
PUBLISHED = "5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333"
# DeformConv came with 19, where axes of reductions are an input.
OPSET = 19
# From this size on a convolution is done row by row.
ROWS_FROM = 7
# Weights of at least this many bytes are looked for by name, all else by these many bytes that are alike.
LARGE = 4096
ALIKE = 32
# As far as the masks may be apart, from 0 to 1.
TOLERANCE = 0.001


class Rebuilt:
    """The model with its deformable convolutions put together again."""

    def __init__(self, model: onnx.ModelProto) -> None:
        self.model = model
        self.constants: dict[str, onnx.TensorProto] = {}
        graph = model.graph
        self.shapes = {tensor.name: list(tensor.dims) for tensor in graph.initializer}
        self.named = {node.name: node for node in graph.node}
        anew: dict[str, list[onnx.NodeProto]] = {}
        for name in self.named:
            if name.endswith("/offset_conv/Conv"):
                last, nodes = self.convolution(name.removesuffix("/offset_conv/Conv"))
                anew[last] = nodes
        nodes = used([part for node in graph.node for part in anew.get(node.name, [node])], graph.output)
        for node in nodes:
            if node.op_type.startswith("Reduce") and node.op_type != "ReduceSum":
                self.take_axes_as_input(node)
        inputs = {name for node in nodes for name in node.input}
        tensors = [tensor for tensor in graph.initializer if tensor.name in inputs] + list(self.constants.values())
        for field in ("node", "initializer", "value_info"):
            graph.ClearField(field)
        graph.node.extend(nodes)
        graph.initializer.extend(tensors)
        model.opset_import[0].version = OPSET
        model.ir_version = 9
        onnx.checker.check_model(model)

    def constant(self, name: str, value: numpy.ndarray) -> str:
        self.constants.setdefault(name, numpy_helper.from_array(value, name))
        return name

    def convolution(self, prefix: str) -> tuple[str, list[onnx.NodeProto]]:
        """The name of the node that ended the convolution below `prefix`, and what comes in its place."""
        offsets, mask = self.named[f"{prefix}/offset_conv/Conv"], self.named[f"{prefix}/Mul"]
        (last,) = (
            node
            for node in self.model.graph.node
            if node.op_type == "Conv" and node.name.startswith(f"{prefix}/") and any("regular_conv" in name for name in node.input)
        )
        source, weights = offsets.input[0], last.input[1]
        bias = last.input[2] if len(last.input) > 2 else ""
        size = self.shapes[weights][2]

        def deform(inputs: list[str], output: str, height: int) -> onnx.NodeProto:
            return helper.make_node(
                "DeformConv", inputs, [output], name=output, kernel_shape=[height, size], pads=[height // 2, size // 2] * 2,
                strides=[1, 1], dilations=[1, 1], group=1, offset_group=1,
            )  # fmt: skip

        if size < ROWS_FROM:
            return last.name, [deform([source, weights, offsets.output[0], bias, mask.output[0]], last.output[0], size)]
        nodes = []
        for part, whole, axis, each in (("w", weights, 2, 1), ("o", offsets.output[0], 1, 2 * size), ("m", mask.output[0], 1, size)):
            lengths = self.constant(f"rows/{each}x{size}", numpy.array([each] * size, numpy.int64))
            rows = [f"{prefix}/{part}{row}" for row in range(size)]
            nodes.append(helper.make_node("Split", [whole, lengths], rows, name=f"{prefix}/{part}", axis=axis))
        total = f"{prefix}/y0"
        for row in range(size):
            # Every row lies in the middle of its own kernel, so how far it was from that of the whole goes to the offsets.
            shift = numpy.zeros((1, 2 * size, 1, 1), numpy.float32)
            shift[0, ::2] = row - size // 2
            moved, result = f"{prefix}/a{row}", f"{prefix}/y{row}"
            nodes.append(helper.make_node("Add", [f"{prefix}/o{row}", self.constant(f"rows/shift{row}", shift)], [moved], name=moved))
            nodes.append(deform([source, f"{prefix}/w{row}", moved, bias if row == 0 else "", f"{prefix}/m{row}"], result, 1))
            if row > 0:
                name = f"{prefix}/s{row}"
                added = last.output[0] if row == size - 1 else name
                nodes.append(helper.make_node("Add", [total, result], [added], name=name))
                total = added
        return last.name, nodes

    def take_axes_as_input(self, node: onnx.NodeProto) -> None:
        for attribute in list(node.attribute):
            if attribute.name == "axes":
                axes = list(attribute.ints)
                node.input.append(self.constant("axes/" + "_".join(map(str, axes)), numpy.array(axes, numpy.int64)))
                node.attribute.remove(attribute)


def used(nodes: list[onnx.NodeProto], outputs: list[onnx.ValueInfoProto]) -> list[onnx.NodeProto]:
    """Those of `nodes` that the outputs come from."""
    makers = {output: index for index, node in enumerate(nodes) for output in node.output}
    needed, wanted = set(), [output.name for output in outputs]
    while wanted:
        index = makers.get(wanted.pop())
        if index is not None and index not in needed:
            needed.add(index)
            wanted += [name for name in nodes[index].input if name]
    return [node for index, node in enumerate(nodes) if index in needed]


def large(model: onnx.ModelProto, data: bytes) -> list[tuple[str, int, int]]:
    """The name of each large tensor, where it is in `data` and how long."""
    found, end = [], 0
    for tensor in model.graph.initializer:
        encoded = tensor.SerializeToString()
        if len(encoded) >= LARGE:
            start = data.index(encoded, end)
            end = start + len(encoded)
            found.append((tensor.name, start, len(encoded)))
    return found


def pieces(published: bytes, built: bytes) -> list[tuple[int, int] | bytes]:
    """What to join to get `built`: where a piece of `published` begins and how long it is, or bytes."""
    originals = {name: start for name, start, _ in large(onnx.load_from_string(published), published)}
    weights = [(start, originals[name], length) for name, start, length in large(onnx.load_from_string(built), built)]
    known: dict[bytes, int] = {}
    gap = 0
    for start, length in [*sorted((original, length) for _, original, length in weights), (len(published), 0)]:
        for at in range(gap, start - ALIKE, ALIKE):
            known.setdefault(published[at : at + ALIKE], at)
        gap = max(gap, start + length)
    joined: list[tuple[int, int] | bytes] = []
    done = 0

    def take(at: int, original: int, length: int) -> None:
        nonlocal done
        while at > done and original > 0 and built[at - 1] == published[original - 1]:
            at, original, length = at - 1, original - 1, length + 1
        if at > done:
            joined.append(built[done:at])
        last = joined[-1] if joined else b""
        if isinstance(last, tuple) and sum(last) == original:
            joined[-1] = (last[0], last[1] + length)
        else:
            joined.append((original, length))
        done = at + length

    at = 0
    for start, original, length in [*weights, (len(built), 0, 0)]:
        while at < start:
            alike = known.get(built[at : at + ALIKE])
            if alike is None or at + ALIKE > start:
                at += 1
                continue
            same = ALIKE
            while at + same < start and alike + same < len(published) and built[at + same] == published[alike + same]:
                same += 1
            take(at, alike, same)
            at += same
        if length:
            take(start, original, length)
            at = start + length
    if done < len(built):
        joined.append(built[done:])
    return joined


def number(value: int) -> bytes:
    encoded = bytearray()
    while value > 0x7F:
        encoded.append(value & 0x7F | 0x80)
        value >>= 7
    return bytes([*encoded, value])


def recipe(joined: list[tuple[int, int] | bytes]) -> bytes:
    encoded, end = b"", 0
    for piece in joined:
        if isinstance(piece, bytes):
            encoded += number(len(piece) * 2 + 1) + piece
            continue
        start, length = piece
        encoded += number(length * 2) + number((start - end) * 2 if start >= end else (end - start) * 2 - 1)
        end = start + length
    return encoded


def apart(published: Path, built: Path) -> float:
    """How far the masks of the two models are apart at most."""
    import onnxruntime

    photo = numpy.random.default_rng(1).normal(size=(1, 3, 1024, 1024)).astype(numpy.float32)
    masks = []
    for path in (published, built):
        session = onnxruntime.InferenceSession(str(path), providers=["CPUExecutionProvider"])
        masks.append(1 / (1 + numpy.exp(-session.run(None, {"input_image": photo})[-1])))
        del session
    return float(numpy.abs(masks[0] - masks[1]).max())


def main() -> None:
    arguments = [argument for argument in sys.argv[1:] if argument != "--no-comparison"]
    source, target = map(Path, arguments)
    published = source.read_bytes()
    if hashlib.sha256(published).hexdigest() != PUBLISHED:
        sys.exit(f"{source} is not the published model")
    built = Rebuilt(onnx.load_from_string(published)).model.SerializeToString(deterministic=True)
    joined = pieces(published, built)
    if b"".join(piece if isinstance(piece, bytes) else published[piece[0] : sum(piece)] for piece in joined) != built:
        sys.exit("the pieces do not make the model")
    target.write_bytes(built)
    RECIPE.write_bytes(recipe(joined))
    for path, data in ((source, published), (target, built), (RECIPE, RECIPE.read_bytes())):
        print(f"{path.name}: {len(data)} bytes, SHA-256 {hashlib.sha256(data).hexdigest()}")
    if "--no-comparison" not in sys.argv and (difference := apart(source, target)) > TOLERANCE:
        sys.exit(f"the masks are up to {difference} apart")


if __name__ == "__main__":
    main()
