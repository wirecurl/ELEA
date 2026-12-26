//! What QR codes say.

use elea_code_text::{Address, Piece, address_in, visible_pieces};
use jni::objects::JString;
use serde_json::json;

use crate::colour::text;
use crate::export::exported;

exported! { "elea.engine.Native"
    /// Where the text of a code leads, if anywhere, and what it says, with what would not show set off.
    fn code_text<'local>(env, code: JString<'local>) -> JString<'local> {
        let code = text(env, &code)?;
        let address = address_in(&code).map(|Address { before, host, after, is_foreign }| {
            json!({ "before": before, "host": host, "after": after, "isForeign": is_foreign })
        });
        let piece = |Piece { text, is_hidden }| json!({ "text": text, "isHidden": is_hidden });
        let pieces: Vec<_> = visible_pieces(&code).into_iter().map(piece).collect();
        Ok(env.new_string(json!({ "address": address, "pieces": pieces }).to_string())?)
    }
}
