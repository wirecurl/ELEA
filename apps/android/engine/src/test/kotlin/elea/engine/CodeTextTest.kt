package elea.engine

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.io.File

class CodeTextTest {
    /** See `crates/code-text`. */
    @Serializable
    private class Cases(
        val addresses: List<AddressCase>,
        val others: List<String>,
        val texts: List<TextCase>,
    )

    @Serializable
    private class AddressCase(
        val text: String,
        val before: String,
        val host: String,
        val after: String,
        val foreign: Boolean = false,
    )

    @Serializable
    private class TextCase(
        val text: String,
        val pieces: List<PieceCase>,
    )

    @Serializable
    private class PieceCase(
        val text: String,
        val hidden: Boolean = false,
    )

    private val cases =
        Json.decodeFromString<Cases>(File("../../../crates/code-text/cases.json").readText())

    @Test
    fun `an address says where a browser goes`() =
        cases.addresses.forEach {
            val address = CodeText.of(it.text).address
            assertEquals(it.text, CodeText.Address(it.before, it.host, it.after, it.foreign), address)
            assertEquals(it.before + it.host + it.after, address?.href)
        }

    @Test
    fun `nothing else leads anywhere`() = cases.others.forEach { assertNull(it, CodeText.of(it).address) }

    @Test
    fun `what would not show is set off`() =
        cases.texts.forEach { case ->
            assertEquals(case.pieces.map { CodeText.Piece(it.text, it.hidden) }, CodeText.of(case.text).pieces)
        }
}
