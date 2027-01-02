package elea.store

import elea.core.Mask
import elea.core.PhotoEdit
import elea.core.Retouch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import mockwebserver3.MockWebServer
import java.io.File
import java.net.InetAddress

// Sync pages as the server writes them.

internal const val ME = "0190a000-0000-7000-8000-0000000000aa"
internal const val BEN = "0190a000-0000-7000-8000-0000000000ab"
internal const val PERSONAL = "0190a000-0000-7000-8000-0000000000b1"
internal const val SHARED = "0190a000-0000-7000-8000-0000000000b2"

/** The id of the thing numbered [number]. */
internal fun id(number: Int) = "0190a000-0000-7000-8000-%012x".format(number)

internal fun page(
    assets: List<String> = emptyList(),
    libraries: List<String> = emptyList(),
    users: List<String> = emptyList(),
    stacks: List<String> = emptyList(),
    albums: List<String> = emptyList(),
    albumAssets: List<String> = emptyList(),
    people: List<String> = emptyList(),
    faces: List<String> = emptyList(),
    tombstones: List<String> = emptyList(),
    cursor: String = "end",
    hasMore: Boolean = false,
    trashDays: Int = 30,
    seq: Long? = null,
) = """
    {"users":$users,"libraries":$libraries,"stacks":$stacks,"assets":$assets,"albums":$albums,
     "albumAssets":$albumAssets,"people":$people,"faces":$faces,"tombstones":$tombstones,"cursor":"$cursor",
     "hasMore":$hasMore,"trashDays":$trashDays,"seq":$seq}
    """

internal fun user(
    id: String = ME,
    name: String = "Anna",
) = """{"id":"$id","name":"$name"}"""

internal fun library(
    id: String = PERSONAL,
    kind: String = "personal",
    members: List<String> = listOf(user()),
) = """{"id":"$id","kind":"$kind","name":null,"members":$members}"""

internal fun asset(
    number: Int,
    taken: String? = "2024-05-01T12:00:00",
    library: String = PERSONAL,
    kind: String = "image",
    size: Pair<Int, Int>? = 4 to 3,
    sha256: String = "%064x".format(number),
    favourite: Boolean = false,
    archived: Boolean = false,
    trashedAt: String? = null,
    thumbhash: String? = "3OcRJYB4d3h/iIeHeEh3eIhw+j3A",
    city: String? = null,
    german: PlaceNames? = null,
    durationMs: Long? = null,
    stack: Int? = null,
    createdAt: String = "2024-06-01T00:00:00Z",
    display: String = "processed",
    contributor: String = ME,
    live: Boolean? = null,
    caption: String? = null,
    trashedBy: String? = null,
    resources: List<String> = listOf(resource(number + 0x1000, sha256 = sha256)),
    edit: String? = null,
    takenByContributor: Boolean? = true,
    traits: Set<String> = emptySet(),
    ownEditAt: String? = null,
    tellsContents: Boolean = true,
    rating: Int? = null,
    keywords: List<String>? = emptyList(),
    trim: String? = null,
    versions: List<String> = emptyList(),
    offsetSeconds: Int? = 7200,
) = """
    {"id":"${id(number)}","libraryId":"$library","contributorId":"$contributor","kind":"$kind","cameraPhoto":true,
     "favourite":$favourite,"archived":$archived,"display":"$display","primaryResourceId":"${id(number + 0x1000)}",
     "createdAt":"$createdAt","trashedAt":${quoted(trashedAt)},"trashedBy":${quoted(trashedBy)},
     "caption":${quoted(caption)},"thumbhash":${quoted(thumbhash)},
     "width":${size?.first},"height":${size?.second},"durationMs":$durationMs,${live?.let { """"livePhoto":$it,""" }.orEmpty()}
     "stackId":${quoted(stack?.let(::id))},
     "capture":${taken?.let {
    """{"local":"$it","offsetSeconds":$offsetSeconds,"source":"${if (offsetSeconds == null) "local" else "offset"}"}"""
}},
     "place":${city?.let {
    """{"id":${placeOf(it)},"city":"$it","countryCode":"DE","latitude":1,"longitude":2,
        "region":${if (german == null) null else "\"Region of $it\""},
        "de":${german?.let { names -> """{"city":"${names.city}","region":${quoted(names.region)}}""" }}}"""
}},
     ${takenByContributor?.let { told ->
    """"takenByContributor":$told,"ownEditAt":${quoted(ownEditAt)},"traits":{"selfie":${"selfie" in traits},
        "panorama":${"panorama" in traits},"screenshot":${"screenshot" in traits}${contents(traits).takeIf {
        tellsContents
    }.orEmpty()}},"""
}.orEmpty()}
     ${keywords?.let { """"rating":$rating,"keywords":${textOf(it)},""" }.orEmpty()}
     "resources":$resources,"edit":$edit,"trim":$trim${if (versions.isEmpty()) "" else ""","versions":$versions"""}}
    """

private fun contents(traits: Set<String>) =
    listOf("document", "receipt", "handwriting", "illustration", "qrCode")
        .joinToString("") { ""","$it":${it in traits}""" }

/** The edit of a photo, which shows the picture numbered [rendering], cut as [geometry], or, without one, its file. */
internal fun edit(
    state: String = "ready",
    rendering: Int? = null,
    settings: String = settings(quarterTurns = 1),
    geometry: Int? = rendering,
    style: String? = null,
) = """{"settings":$settings,"state":"$state","style":$style,"rendering":${rendering?.let {
    """{"id":"${id(it)}","geometryId":${geometry?.let { name -> "\"${id(name)}\"" }},"width":3,"height":4,"size":10}"""
}}}"""

/** A state of a photo with these [settings] that is kept under a name. */
internal fun version(
    name: String,
    settings: String = settings(quarterTurns = 1),
    style: String? = null,
) = """{"name":"$name","edit":$settings,"style":$style}"""

/** The part of a video, of which the server made the video numbered [rendering]. */
internal fun trim(
    startMs: Long,
    endMs: Long,
    state: String = "ready",
    rendering: Int? = if (state == "ready") 0x900 else null,
    delayMs: Long? = null,
) = """{"startMs":$startMs,"endMs":$endMs,"state":"$state","renderingId":${quoted(rendering?.let(::id))},
    "downloadDelayMs":$delayMs}"""

internal fun settings(
    quarterTurns: Int = 0,
    crop: String = """{"left":0.0,"top":0.0,"width":1.0,"height":1.0}""",
    more: String = "",
) = """{"mirrored":false,"quarterTurns":$quarterTurns,"straighten":0.0,"crop":$crop$more}"""

/** For [settings], a mask of the subject in the [map], on top of another. */
internal fun masksOf(
    map: String,
    exposure: Double = 1.0,
) = ""","masks":[{"strokes":[{"radius":0.1,"softness":50.0,"points":[[0.1,0.2]]}]},""" +
    """{"circle":{"centre":[0.5,0.3],"radii":[0.2,0.1],"feather":50.0},"parts":[{"subject":{"map":"$map"}}],""" +
    """"adjustments":{"exposure":$exposure}}]"""

/** The id of a place by its name. */
internal fun placeOf(city: String) = (city.hashCode() and 0xffff).toLong()

internal fun resource(
    number: Int,
    role: String = "photo",
    sha256: String = "%064x".format(number),
    raw: Boolean = false,
    name: String? = null,
    size: Int = 10,
    mimeType: String? = "image/jpeg",
    pixels: Pair<Int, Int>? = null,
    durationMs: Long? = null,
) = """
    {"id":"${id(number)}","role":"$role","sha256":"$sha256","size":$size,"cameraRaw":$raw,
     "width":${pixels?.first},"height":${pixels?.second},"durationMs":$durationMs,
     "originalFilename":${quoted(name)},"mimeType":${quoted(mimeType)},"createdAt":"2024-06-01T00:00:00Z"}
    """

/** Writes down what it was to draw instead of drawing it. */
internal object WritingPainter : EditPainter {
    override suspend fun isWide(file: PhoneFile) = file.name.startsWith("wide")

    override fun knows(colour: String) = "later" !in colour

    override fun isSame(
        one: String,
        other: String,
    ) = plain(one) == plain(other)

    /** Takes haze for light of a later app. */
    override fun unknownOf(state: String): String? =
        EditSettings.of(state).run {
            if (isKnown) Json.parseToJsonElement(adjustmentsIn(text)).jsonObject["haze"]?.toString() else text
        }

    /** Says whether the light behind the photo could be had, for what would start from it. */
    override fun copied(
        colour: String,
        had: String,
        masks: List<Mask>,
        hasRaw: Boolean,
    ) = if (RAW in colour && !hasRaw) colour.replace(RAW, "\"was\":[${masks.size},$had]") else colour

    /** Without the word for what there is none of. */
    private fun plain(state: String) = Json.parseToJsonElement(state).jsonObject.filterValues { it !in NOTHING }

    override suspend fun draw(
        file: File,
        retouch: Retouch,
        edit: PhotoEdit,
        light: EditLight?,
        side: Int,
    ) = "${file.readText()} by ${edit.quarterTurns} within ${edit.crop.width} at $side${lit(light)}${healed(retouch)}"
        .encodeToByteArray()

    override suspend fun draw(
        file: PhoneFile,
        retouch: Retouch,
        edit: PhotoEdit,
        light: EditLight?,
        side: Int,
    ) = "${file.media} by ${edit.quarterTurns} within ${edit.crop.width} at $side${lit(light)}${healed(retouch)}"
        .encodeToByteArray()

    private fun healed(retouch: Retouch) =
        retouch.run { if (isEmpty) "" else " without ${spots.size} spots and ${eyes.size} red eyes" }

    private fun lit(light: EditLight?) =
        light
            ?.let {
                " in ${adjustmentsIn(it.colour)}${it.table?.decodeToString()?.let { table -> " of $table" }.orEmpty()}"
            }?.plus(light.maps.values.joinToString("") { " around ${it.decodeToString()}" })
            ?.plus(light.sensor?.let { " from ${it.picture.readText()}" }.orEmpty())
            ?.plus(" for ${light.longest} pixels")
            .orEmpty()
}

private val NONE = JsonObject(emptyMap())
private val NOTHING = setOf(NONE, JsonArray(emptyList()), JsonPrimitive(0))

/** What light and colour have that start from the light behind a RAW. */
internal const val RAW = "\"raw\":1"

/** Those of light and colour, `{}` for none. */
internal fun adjustmentsIn(colour: String): String =
    "${Json.parseToJsonElement(colour).jsonObject["adjustments"] ?: NONE}"

/** A queue that knows of edits what the [WritingPainter] does. */
internal fun Changes(database: Database) = Changes(database, WritingPainter)

internal fun stack(
    number: Int,
    keyAsset: Int,
    library: String = PERSONAL,
    kind: String = "burst",
) = """{"id":"${id(number)}","libraryId":"$library","kind":"$kind","keyAssetId":"${id(keyAsset)}"}"""

internal fun album(
    number: Int,
    name: String = "Trip",
    createdAt: String = "2024-06-01T00:00:00Z",
) = """{"id":"${id(number)}","name":"$name","createdAt":"$createdAt"}"""

internal fun entry(
    album: Int,
    asset: Int,
    addedAt: String = "2024-06-01T00:00:00Z",
) = """{"albumId":"${id(album)}","assetId":"${id(asset)}","addedAt":"$addedAt"}"""

internal fun person(
    number: Int,
    name: String? = null,
    library: String = PERSONAL,
    hidden: Boolean = false,
    cover: Int? = null,
) = """
    {"id":"${id(number)}","libraryId":"$library","name":${quoted(name)},"hidden":$hidden,
     "coverFaceId":${quoted(cover?.let(::id))}}
    """

/** A face as large as [size] of the photo, [left] of which is before it. */
internal fun face(
    number: Int,
    asset: Int,
    person: Int? = null,
    left: Double = 0.25,
    size: Double = 0.2,
    top: Double = 0.125,
) = """
    {"id":"${id(number)}","assetId":"${id(asset)}","personId":${quoted(person?.let(::id))},
     "left":$left,"top":$top,"width":$size,"height":$size}
    """

/** An album as `GET /api/albums` has it, shared with the user by Ben unless they have another [role]. */
internal fun told(
    number: Int,
    name: String = "Trip",
    count: Int = 0,
    role: String = "viewer",
    owner: String = if (role == "owner") user() else user(BEN, "Ben"),
    members: Int = 1,
    smart: Boolean = false,
    criteriaGone: Boolean = false,
    cover: Int? = null,
    coverInLibrary: Boolean = false,
    coverChosen: Boolean = false,
    thumbhash: String? = "3OcRJYB4d3h/iIeHeEh3eIhw+j3A",
    createdAt: String = "2024-06-01T00:00:00Z",
    asOf: Long? = null,
) = """
    {"id":"${id(number)}","name":"$name","createdAt":"$createdAt","assetCount":$count,"asOf":$asOf,
     "coverAssetId":${quoted(cover?.let(::id))},"coverThumbhash":${quoted(thumbhash.takeIf { cover != null })},
     "coverInLibrary":$coverInLibrary,"coverChosen":$coverChosen,"owner":$owner,"role":"$role","memberCount":$members,"smart":$smart,
     "criteriaGone":$criteriaGone}
    """

/** What is in an album as `GET /api/albums/{id}/assets` has it: seen through the album alone. */
internal fun seenItem(
    number: Int,
    taken: String? = "2024-05-01T12:00:00",
    kind: String = "image",
    canDownload: Boolean = false,
    canRemove: Boolean = false,
    addedBy: String = user(BEN, "Ben"),
    thumbhash: String? = "3OcRJYB4d3h/iIeHeEh3eIhw+j3A",
) = """
    {"asset":{"source":"album","canDownload":$canDownload,"picture":{"id":"${id(number)}","kind":"$kind",
     "capturedLocal":${quoted(taken)},"width":3,"height":4,"durationMs":${if (kind == "video") 9000 else null},
     "livePhoto":false,"thumbhash":${quoted(thumbhash)}}},"addedBy":$addedBy,"canRemove":$canRemove}
    """

/** The same in a library of the user. */
internal fun ownItem(
    number: Int,
    addedBy: String = user(),
    canRemove: Boolean = true,
) = """
    {"asset":{"source":"library","id":"${id(number)}","kind":"image"},"addedBy":$addedBy,"canRemove":$canRemove}
    """

internal fun items(
    vararg items: String,
    hasMore: Boolean = false,
) = """{"items":${items.toList()},"hasMore":$hasMore}"""

internal fun gone(
    kind: String,
    id: String,
) = """{"kind":"$kind","id":"$id"}"""

internal fun goneEntry(
    album: Int,
    asset: Int,
) = """{"kind":"albumAsset","albumId":"${id(album)}","assetId":"${id(asset)}"}"""

private fun quoted(text: String?) = text?.let { "\"$it\"" }

private val JSON = Json { ignoreUnknownKeys = true }

internal fun parsed(page: String): SyncPage = JSON.decodeFromString(page)

internal fun parsedAlbums(list: String): List<ToldAlbum> = JSON.decodeFromString(list)

/** Under the address itself: `localhost` is also `::1`, where another program may listen on the same port. */
internal fun MockWebServer.startOnLoopback() =
    start(InetAddress.getByAddress("127.0.0.1", byteArrayOf(127, 0, 0, 1)), 0)
