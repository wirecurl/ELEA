#!/usr/bin/env python3
"""Builds the model files of Elea's smart search from SigLIP 2 ViT-B/16 at 224 px, and checks them.

Downloads the open_clip weights of timm/ViT-B-16-SigLIP2 at a pinned revision, checked by SHA-256, and exports the
image and text towers to ONNX. Their weights are then quantised to int8, except the MLP output projections: int8
there breaks the image tower (cosine 0.85 against f32). Finally the int8 embeddings are compared with the f32 ones
on every JPEG in <photos> and on a list of English and German queries; the run fails when the mean cosine is below
0.99. Writes the files and report.json, with sources, tool versions, hashes and cosines, to <out>.

    python3 -m venv venv
    venv/bin/pip install --index-url https://download.pytorch.org/whl/cpu torch==2.16.0 torchvision==0.29.1
    venv/bin/pip install -r scripts/siglip2-requirements.txt
    venv/bin/python -I scripts/siglip2-model.py <work> <out> <photos>

The files are Apache-2.0 like the weights, and modified (exported and quantised) by this script.
"""

import hashlib
import importlib.metadata
import json
import os
import re
import string
import sys
import urllib.request
from pathlib import Path

# ONNX Runtime reports to Microsoft unless this is set before it is imported.
os.environ["ORT_DISABLE_TELEMETRY"] = "1"

REPOSITORY = "timm/ViT-B-16-SigLIP2"
REVISION = "eee10eff6dd8cabae2d7f379d4e8cfcd352030aa"
SOURCES = {
    "open_clip_model.safetensors": "d0a51069d2fa6c95b371b3bffd2a2c765c1815004798ee99f075290dbca73041",
    "open_clip_config.json": "d0b2ac6d4524cb95287138b9e5fa345211be7242e5da7eb55be894614be33987",
    "tokenizer.json": "220c63d496e0c14e63eb656c91e0215e926202e4c74b1f089e09f1920d779b04",
    "tokenizer_config.json": "513e778583a9ac0b74ae47784216f9d654d5132eee62d777597f5e842701323c",
    "special_tokens_map.json": "d4671afd8f9b1ccd170443bd5478c0cc40fdbddc9343034caf6984ffd388b2c4",
    "README.md": "46ea025f4a4f2930e75fb9528a8b709bb034501954000dfc152acd7a02e188a4",
}
VISUAL = "siglip2-b16-224-visual-int8.onnx"
TEXTUAL = "siglip2-b16-224-textual-int8.onnx"
TOKENIZER = "siglip2-tokenizer.json"
IMAGE_SIZE = 224
CONTEXT_LENGTH = 64
# The MLP output projections stay f32: those of the 12 image blocks and the attention pooling head (timm), and of the
# 12 text blocks (open_clip).
KEEP_F32 = re.compile(r"\.mlp\.(fc2|c_proj)$")
MIN_MEAN_COSINE = 0.99
QUERIES = [
    "a dog on the beach",
    "Hund am Strand",
    "sunset over the sea",
    "Sonnenuntergang",
    "birthday cake with candles",
    "Geburtstagstorte",
    "snow in the mountains",
    "Schnee in den Bergen",
    "a cat looking up",
    "Katze schaut nach oben",
    "city skyline at night",
    "Stadt bei Nacht",
    "a red bicycle",
    "Fahrrad",
    "pizza in a cardboard box",
    "Essen auf dem Tisch",
    "christmas tree with lights",
    "Weihnachtsbaum",
    "children playing outside",
    "Kinder spielen draußen",
    "a sailing boat on a lake",
    "Segelboot",
    "group photo",
    "Gruppenfoto",
]


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def download(work):
    source = work / "source"
    source.mkdir(parents=True, exist_ok=True)
    for name, expected in SOURCES.items():
        path = source / name
        if not path.exists() or sha256(path) != expected:
            url = f"https://huggingface.co/{REPOSITORY}/resolve/{REVISION}/{name}"
            print("downloading", url, flush=True)
            partial = path.with_suffix(path.suffix + ".part")
            with urllib.request.urlopen(url, timeout=600) as response, open(partial, "wb") as file:
                while block := response.read(1 << 20):
                    file.write(block)
            if sha256(partial) != expected:
                partial.unlink()
                sys.exit(f"{name}: the download does not have the pinned SHA-256")
            partial.rename(path)
    return source


def export(source, work):
    import open_clip
    import torch

    model = open_clip.create_model(f"local-dir:{source}")
    model.eval()

    class Visual(torch.nn.Module):
        def __init__(self):
            super().__init__()
            self.model = model

        def forward(self, image):
            return self.model.encode_image(image)

    class Textual(torch.nn.Module):
        def __init__(self):
            super().__init__()
            self.model = model

        def forward(self, text):
            return self.model.encode_text(text)

    batch = torch.export.Dim("batch", min=1, max=64)
    visual, textual = work / "visual-f32.onnx", work / "textual-f32.onnx"
    torch.onnx.export(
        Visual(),
        (torch.zeros(1, 3, IMAGE_SIZE, IMAGE_SIZE),),
        visual,
        input_names=["image"],
        output_names=["image_embedding"],
        dynamo=True,
        dynamic_shapes={"image": {0: batch}},
        external_data=False,
    )
    torch.onnx.export(
        Textual(),
        (torch.zeros(1, CONTEXT_LENGTH, dtype=torch.int64),),
        textual,
        input_names=["text"],
        output_names=["text_embedding"],
        dynamo=True,
        dynamic_shapes={"text": {0: batch}},
        external_data=False,
    )
    return visual, textual


def fold_constants(path):
    """Computes the Splits and Transposes of weights ahead, as the quantiser only takes a MatMul whose weight is a
    constant: the text tower's attention cuts its query, key and value weights from one tensor."""
    import numpy
    import onnx
    from onnx import numpy_helper

    model = onnx.load(path)
    graph = model.graph
    constants = {tensor.name: tensor for tensor in graph.initializer}

    def attribute(node, name, default):
        return next((onnx.helper.get_attribute_value(a) for a in node.attribute if a.name == name), default)

    folded = True
    while folded:
        folded = False
        for node in list(graph.node):
            if node.op_type not in ("Split", "Transpose") or node.input[0] not in constants:
                continue
            data = numpy_helper.to_array(constants[node.input[0]])
            if node.op_type == "Transpose":
                parts = [numpy.transpose(data, attribute(node, "perm", None))]
            elif len(node.input) > 1 and node.input[1]:
                if node.input[1] not in constants:
                    continue
                sizes = numpy_helper.to_array(constants[node.input[1]])
                parts = numpy.split(data, numpy.cumsum(sizes)[:-1], axis=attribute(node, "axis", 0))
            else:
                parts = numpy.split(data, len(node.output), axis=attribute(node, "axis", 0))
            for name, part in zip(node.output, parts):
                constants[name] = numpy_helper.from_array(numpy.ascontiguousarray(part), name)
                graph.initializer.append(constants[name])
            graph.node.remove(node)
            folded = True
    used = {name for node in graph.node for name in node.input} | {output.name for output in graph.output}
    for tensor in list(graph.initializer):
        if tensor.name not in used:
            graph.initializer.remove(tensor)
    onnx.save(model, path)


def kept_f32(path):
    import onnx

    graph = onnx.load(path, load_external_data=False).graph
    kept = []
    for node in graph.node:
        if node.op_type != "MatMul":
            continue
        scopes = next((p.value for p in node.metadata_props if p.key == "pkg.torch.onnx.name_scopes"), "[]")
        if any(KEEP_F32.search(scope) for scope in json.loads(scopes.replace("'", '"'))):
            kept.append(node.name)
    return kept


def quantise(f32, int8, ops, projections):
    from onnxruntime.quantization import QuantType, quantize_dynamic

    fold_constants(f32)
    kept = kept_f32(f32)
    if len(kept) != projections:
        sys.exit(f"{f32.name}: expected {projections} MLP output projections, found {len(kept)}")
    quantize_dynamic(
        f32,
        int8,
        weight_type=QuantType.QInt8,
        per_channel=True,
        op_types_to_quantize=ops,
        nodes_to_exclude=kept,
        extra_options={"MatMulConstBOnly": True},
    )
    return len(kept)


def session(path):
    import onnxruntime

    options = onnxruntime.SessionOptions()
    options.graph_optimization_level = onnxruntime.GraphOptimizationLevel.ORT_ENABLE_ALL
    return onnxruntime.InferenceSession(path, options, providers=["CPUExecutionProvider"])


def pixels(path):
    """Squashes the photo to 224 x 224 with bicubic filtering and scales it to [-1, 1], as SigLIP 2 was trained."""
    import numpy
    from PIL import Image

    image = Image.open(path).convert("RGB").resize((IMAGE_SIZE, IMAGE_SIZE), Image.BICUBIC)
    array = (numpy.asarray(image, dtype=numpy.float32) / 255 - 0.5) / 0.5
    return array.transpose(2, 0, 1)[None]


def canonical(text):
    """open_clip's `canonicalize_text`: underscores to spaces, no ASCII punctuation, lower case, single spaces."""
    text = text.replace("_", " ").translate(str.maketrans("", "", string.punctuation)).lower()
    return " ".join(text.split())


def tokens(tokenizer, text):
    import numpy

    return numpy.array([tokenizer.encode(canonical(text)).ids], dtype=numpy.int64)


def embeddings(model, inputs, name):
    import numpy

    run = session(model)
    rows = numpy.concatenate([run.run(None, {name: value})[0] for value in inputs])
    return rows / numpy.linalg.norm(rows, axis=1, keepdims=True)


def compare(f32, int8, inputs, name):
    cosines = (embeddings(f32, inputs, name) * embeddings(int8, inputs, name)).sum(axis=1)
    return {"count": len(cosines), "min": round(float(cosines.min()), 4), "mean": round(float(cosines.mean()), 4)}


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    work, out, photos = (Path(arg).resolve() for arg in sys.argv[1:])
    work.mkdir(parents=True, exist_ok=True)
    out.mkdir(parents=True, exist_ok=True)
    images = sorted(p for p in photos.iterdir() if p.suffix.lower() in (".jpg", ".jpeg"))
    if len(images) < 10:
        sys.exit(f"{photos}: needs at least 10 JPEG photos for the check")

    source = download(work)
    visual_f32, textual_f32 = export(source, work)
    kept = {
        VISUAL: quantise(visual_f32, out / VISUAL, ["MatMul"], 13),
        TEXTUAL: quantise(textual_f32, out / TEXTUAL, ["MatMul", "Gather"], 12),
    }
    (out / TOKENIZER).write_bytes((source / "tokenizer.json").read_bytes())

    from tokenizers import Tokenizer

    tokenizer = Tokenizer.from_file(str(out / TOKENIZER))
    tokenizer.enable_padding(length=CONTEXT_LENGTH, pad_id=tokenizer.token_to_id("<pad>"), pad_token="<pad>")
    tokenizer.enable_truncation(max_length=CONTEXT_LENGTH)
    image_cosine = compare(visual_f32, out / VISUAL, [pixels(p) for p in images], "image")
    text_cosine = compare(textual_f32, out / TEXTUAL, [tokens(tokenizer, q) for q in QUERIES], "text")

    report = {
        "source": {"repository": REPOSITORY, "revision": REVISION, "sha256": SOURCES},
        "tools": {
            name: importlib.metadata.version(name)
            for name in ["torch", "open_clip_torch", "timm", "onnx", "onnxscript", "onnxruntime", "tokenizers"]
        },
        "keptF32": kept,
        "cosine": {"image": image_cosine, "text": text_cosine},
        "files": {
            name: {"size": os.path.getsize(out / name), "sha256": sha256(out / name)}
            for name in [VISUAL, TEXTUAL, TOKENIZER]
        },
    }
    (out / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))
    if min(image_cosine["mean"], text_cosine["mean"]) < MIN_MEAN_COSINE:
        sys.exit(f"the int8 embeddings differ from f32: mean cosine below {MIN_MEAN_COSINE}")


if __name__ == "__main__":
    main()
