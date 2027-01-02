package elea.engine

import elea.core.Full
import elea.core.Mask
import elea.core.Subject
import elea.core.SubjectKind
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.intOrNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test
import java.io.File

/** Those of the crate `elea-editing`, by which the web app is held to the same. */
class ImprovementsTest {
    @Serializable
    private class Cases(
        val laid: List<LaidCase>,
        val skies: List<Picture>,
        val subjects: List<Picture>,
    )

    @Serializable
    private class LaidCase(
        val name: String,
        val raw: Int? = null,
        val masks: List<Mask>,
        val subject: Subject,
        val next: Chosen?,
        val before: Chosen?,
        val result: List<Mask> = emptyList(),
        val full: String? = null,
    )

    @Serializable
    private data class Chosen(
        val improvement: Improvement,
        val strength: Int,
    )

    @Serializable
    private class Picture(
        val name: String,
        val size: List<Int>,
        val pixels: List<Int>,
        val map: Found,
        /** In percent, or why not; empty where nothing of it is there. */
        val starts: Map<Improvement, JsonPrimitive>,
    ) {
        @Serializable
        class Found(
            val size: List<Int>,
            val cells: List<Int>,
        )

        fun unsuited(improvement: Improvement): Unsuited? =
            starts[improvement]?.takeIf { it.isString }?.let { Json.decodeFromJsonElement(it) }

        val opaque: Pixels
            get() {
                val colours = pixels.chunked(3).flatMap { it + 255 }
                return Pixels(size[0], size[1], ByteArray(colours.size) { colours[it].toByte() })
            }
        val found get() = Cells(map.size[0], ByteArray(map.cells.size) { map.cells[it].toByte() })
    }

    private val lenient = Json { ignoreUnknownKeys = true }
    private val cases =
        lenient.decodeFromString<Cases>(File("../../../crates/editing/improvement-cases.json").readText())

    @Test
    fun `improvements are laid on and told as everywhere`() {
        for (case in cases.laid) {
            val base = if (case.raw == null) Base.PICTURE else Base.LIGHT
            val improved = if (case.subject.kind == SubjectKind.SKY) Improved.SKY else Improved.SUBJECT
            val before = case.masks.improvements(base)[improved]
            assertEquals(case.name, case.before, before?.let { Chosen(it.improvement, it.strength) })
            val made = case.masks.withImprovement(case.next?.improvement, case.next?.strength ?: 0, case.subject, base)
            assertEquals(case.name, Laying(case.result, case.full?.let { Full.valueOf(it.uppercase()) }), made)
            val after = made.masks.improvements(base)[improved]
            if (made.full == null) {
                assertEquals(case.name, case.next, after?.let { Chosen(it.improvement, it.strength) })
            }
            if (after != null) assertEquals(case.name, case.subject, after.subject)
        }
    }

    @Test
    fun `every improvement is known by its key`() {
        for (improvement in Improvement.entries) {
            val kind = if (improvement.improved == Improved.SKY) SubjectKind.SKY else SubjectKind.EVERYONE
            val made = emptyList<Mask>().withImprovement(improvement, 42, Subject(MAP, kind), Base.PICTURE)
            val laid = made.masks.improvements(Base.PICTURE)
            val expected = LaidImprovement(improvement, 42, Subject(MAP, kind), made.masks.indices.toList())
            assertEquals(mapOf(improvement.improved to expected), laid)
        }
    }

    @Test
    fun `a strength that there is none of is refused`() {
        for (strength in listOf(-1, 0, 101, 256)) {
            assertThrows(RuntimeException::class.java) {
                emptyList<Mask>()
                    .withImprovement(Improvement.BLUER, strength, Subject(MAP, SubjectKind.SKY), Base.PICTURE)
            }
        }
    }

    @Test
    fun `how strong each begins is read from a photo as everywhere`() {
        for ((pictures, improved) in listOf(cases.skies to Improved.SKY, cases.subjects to Improved.SUBJECT)) {
            val offered = Improvement.entries.filter { it.improved == improved }
            for (picture in pictures) {
                val expected = offered.map { Start(it, picture.starts[it]?.intOrNull, picture.unsuited(it)) }
                val starts = startsOf(picture.opaque, picture.found, improved)
                assertEquals(picture.name, expected.takeIf { picture.starts.isNotEmpty() }, starts)
            }
        }
    }

    @Test
    fun `nothing begins where nothing of it is there`() {
        val grey = Pixels(2, 2, ByteArray(16) { 120 })
        for (improved in Improved.entries) assertNull(startsOf(grey, Cells(2, ByteArray(4)), improved))
    }

    private companion object {
        val MAP = "5b".repeat(32)
    }
}
