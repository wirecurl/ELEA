//! The subjects of photos: a model finds where they are, for edits that change only them or only what is around them.

use crate::ml::{Package, Publication, Spec};

/// `BiRefNet` lite, built by `scripts/subject-model.py` to need a quarter of the memory.
pub const BIREFNET_LITE: SubjectSet = SubjectSet {
    id: "birefnet-lite-v1",
    package: Package {
        files: &[Spec {
            name: "birefnet-lite-rows.onnx",
            path: None,
            size: 181_166_432,
            sha256: "42c53d6aeefd42a3c729665622b084ebc5aa783605362d93d7ea7881c5e207ce",
        }],
        publisher: "https://github.com/ZhengPeng7/BiRefNet/releases/download/v1/",
        publication: Publication::Source {
            file: Spec {
                name: "BiRefNet-general-bb_swin_v1_tiny-epoch_232.onnx",
                path: None,
                size: 224_005_088,
                sha256: "5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333",
            },
            recipe: include_bytes!("birefnet-lite.recipe"),
        },
    },
};

/// A model that finds subjects.
#[derive(Debug)]
pub struct SubjectSet {
    /// Kept with what was found; another model looks again.
    pub id: &'static str,
    pub package: Package,
}
