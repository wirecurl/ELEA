package elea.android.ui.photos.versions

import elea.android.R
import elea.android.ui.photos.versions.ShownState.Place
import elea.core.PhotoEdit
import elea.engine.Colour
import elea.engine.Setting
import elea.store.AssetEdit
import elea.store.EditState
import elea.store.PhotoState
import elea.store.PhotoVersion
import elea.store.VersionNames
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ShownStatesTest {
    private val turned = PhotoState(PhotoEdit(quarterTurns = 1), "{}")
    private val upsideDown = PhotoState(PhotoEdit(quarterTurns = 2), "{}")
    private val bright = PhotoState(PhotoEdit.NONE, Colour.PLAIN.with(Setting.EXPOSURE, 1.0).text)
    private val silver = PhotoState(PhotoEdit.NONE, colourOf("silver"))
    private val naming = VersionNaming({ "Version $it" }, { "Look ${it.look}" })

    private fun colourOf(look: String) =
        """{"look":{"name":"$look","strength":100.0}}""".let {
            """{"adjustments":$it,"style":{"strength":100.0,"adjustments":$it,"fitted":$it}}"""
        }

    private fun edit(
        state: PhotoState,
        isKnown: Boolean = true,
    ) = AssetEdit(state.edit, isKnown, state != turned, state.colour, state.masks, state.retouch, EditState.READY)

    private fun versions(vararg names: Pair<String, PhotoState>) =
        names.map { (name, state) -> PhotoVersion(name, state, isShown = false) }

    private fun List<ShownState>.told() = map { it.place to it.isShown }

    @Test
    fun `a photo as it was taken shows as its original, next to its versions`() {
        assertEquals(listOf(Place.Original to true), statesOf(edit = null, emptyList()).told())
        assertEquals(
            "in the order of the server",
            listOf(Place.Named("b") to false, Place.Named("a") to false, Place.Original to true),
            statesOf(edit = null, versions("b" to bright, "a" to turned)).told(),
        )
    }

    @Test
    fun `what the photo shows comes first unless it has a name`() {
        val kept = versions("a" to turned)
        val states = statesOf(edit(bright), kept)
        assertEquals(listOf(Place.Now to true, Place.Named("a") to false, Place.Original to false), states.told())
        assertEquals(bright, states.first().state)

        val shown = listOf(kept.single().copy(isShown = true))
        assertEquals(listOf(Place.Named("a") to true, Place.Original to false), statesOf(edit(turned), shown).told())
    }

    @Test
    fun `an edit that was reset is the original`() {
        val states = statesOf(edit(PhotoState.ORIGINAL), emptyList())
        assertEquals(listOf(Place.Original to true), states.told())
    }

    @Test
    fun `what only a later app knows all of is there, and is not taken for the original`() {
        val states = statesOf(edit(PhotoState.ORIGINAL, isKnown = false), emptyList())
        assertEquals(listOf(Place.Now to true, Place.Original to false), states.told())
        assertFalse(states.first().isKnown)
    }

    @Test
    fun `a state is found among the versions however it is written`() {
        val kept = versions("a" to turned, "b" to bright)
        val written = PhotoState(PhotoEdit.NONE, """{"adjustments":{"exposure":1,"contrast":0.0}}""")
        assertEquals("b", kept.of(written)?.name)
        assertNull(kept.of(upsideDown))
        assertFalse("what cannot be read is like nothing", isAlike("{}", turned.text))
    }

    @Test
    fun `a name to begin with is that of the look, or the next number`() {
        assertEquals("Version 1", naming.suggested(turned.colour, emptyList()))
        assertEquals("a gap is filled", "Version 2", naming.suggested(turned.colour, listOf("Version 1", "Version 3")))
        assertEquals("Look silver", naming.suggested(silver.colour, emptyList()))
        assertEquals("Version 1", naming.suggested(silver.colour, listOf("Look silver")))
        val long = VersionNaming({ "Version $it" }, { "x".repeat(81) })
        assertEquals("Version 1", long.suggested(silver.colour, emptyList()))
    }

    @Test
    fun `saving keeps what was before, unless that has a name or is the original`() {
        val names = SavedNames(turned, bright, emptyList(), naming)
        assertEquals("the first is for what was before", "Version 2", names.suggested)
        assertEquals(VersionNames("Version 2", earlier = "Version 1"), names.with("Version 2"))
        assertEquals("the one that is free then", VersionNames("Version 1", "Version 2"), names.with("Version 1"))

        val kept = SavedNames(turned, bright, versions("a" to turned), naming)
        assertEquals(VersionNames("Version 1"), kept.with(kept.suggested))
        assertEquals(VersionNames("b"), SavedNames(PhotoState.ORIGINAL, bright, emptyList(), naming).with("b"))
        assertEquals("nothing changes", VersionNames("b"), SavedNames(bright, bright, emptyList(), naming).with("b"))
    }

    @Test
    fun `a state that has a name begins with that`() {
        val names = SavedNames(turned, bright, versions("a" to bright), naming)
        assertEquals("a", names.own)
        assertEquals("a", names.suggested)
    }

    @Test
    fun `what was before goes without a name where there is room for one alone`() {
        val many = versions(*(1..19).map { "v$it" to upsideDown }.toTypedArray())
        val names = SavedNames(turned, bright, many, naming)
        assertEquals(VersionNames("new"), names.with("new"))
        assertEquals("one that is there takes no room", VersionNames("v3", "Version 1"), names.with("v3"))
    }

    @Test
    fun `names are as the server takes them`() {
        assertEquals(R.string.name_missing, versionNameProblem(""))
        assertNull("an emoji is one character", versionNameProblem("🏖".repeat(80)))
        assertEquals(R.string.version_name_too_long, versionNameProblem("a".repeat(81)))

        val twenty = (1..20).map { "v$it" }
        assertEquals(R.string.refused_versions_full, newVersionNameProblem("new", twenty))
        assertNull("it takes the place of another", newVersionNameProblem("v7", twenty))
        assertNull(newVersionNameProblem("new", twenty.drop(1)))

        assertNull("left as it is", renamedVersionProblem("v1", old = "v1", twenty))
        assertEquals(R.string.version_taken, renamedVersionProblem("v2", old = "v1", twenty))
        assertTrue(renamedVersionProblem("new", old = "v1", twenty) == null)
    }
}
