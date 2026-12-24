package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.time.Instant
import java.time.LocalDate
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import kotlin.time.Duration.Companion.seconds

class HouseholdTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val cache by lazy { folder.newFolder() }
    private val server = MockWebServer()

    /** What was asked, as `METHOD path` with the body, but for the syncs. */
    private val asked = CopyOnWriteArrayList<Pair<String, String>>()

    /** The answers by `METHOD path`. */
    private val answers = ConcurrentHashMap<String, (RecordedRequest) -> MockResponse>()

    private val trashed = "2026-12-20T10:00:00Z"
    private val everyone = listOf(user(), user(BEN, "Ben"))

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    val name = "${request.method} ${request.url.encodedPath}"
                    if (request.method != "GET") asked += name to request.body?.utf8().orEmpty()
                    return answers[name]?.invoke(request) ?: answer(404, """{"error":"not_found","message":""}""")
                }
            }
        on("GET /api/libraries/shared/invitations", "[]")
        on("GET /api/me/notices", """{"notices":[],"unseen":0,"hasMore":false}""")
        on("GET /api/me/notice-settings", """{"trashed":true}""")
        sync(asset(1), asset(2, trashedAt = trashed), asset(3, trashedAt = trashed))
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun answer(
        status: Int,
        body: String = "",
    ) = MockResponse
        .Builder()
        .code(status)
        .body(body)
        .build()

    private fun on(
        name: String,
        body: String,
        status: Int = 200,
    ) {
        answers[name] = { answer(status, body) }
    }

    private fun sync(
        vararg assets: String,
        members: List<String> = everyone,
    ) = on(
        "GET /api/sync",
        page(
            users = everyone,
            libraries = listOf(library(), library(SHARED, "shared", members)),
            assets = assets.toList(),
        ),
    )

    private fun test(block: suspend (Library) -> Unit) =
        runBlocking {
            val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
            Library.open(folder.root, cache, ME, api, WritingPainter).use { withTimeout(20.seconds) { block(it) } }
        }

    private fun notice(
        number: Int,
        assets: List<Int>,
        seen: Boolean = false,
        deleted: Int = 0,
        previews: List<Int> = emptyList(),
    ) = """
        {"id":"${id(number)}","trashedBy":[${user(BEN, "Ben")}],"updatedAt":"$trashed",
         "seenAt":${if (seen) "\"$trashed\"" else "null"},"count":${assets.size + deleted},"deleted":$deleted,
         "assetIds":${assets.map { "\"${id(it)}\"" }},"previews":${previews.map(::asset)}}
        """

    private fun notices(
        vararg notices: String,
        hasMore: Boolean = false,
    ) = """{"notices":${notices.toList()},"unseen":1,"hasMore":$hasMore}"""

    private fun invitation(
        number: Int,
        user: String = user(),
        by: String = user(BEN, "Ben"),
    ) = """{"id":"${id(number)}","user":$user,"invitedBy":$by,"createdAt":"$trashed"}"""

    private suspend fun Household.told() = checkNotNull(notices.first())

    @Test
    fun `knows the members from the store, also offline`() {
        test { it.refresh() }
        server.close()
        test { library ->
            val shared = checkNotNull(library.household.sharedLibrary.first())
            assertEquals(listOf(User(ME, "Anna"), User(BEN, "Ben")), shared.members)
            assertNull("only the server knows", library.household.invitations.first())
            assertNull(library.household.notices.first())
        }
    }

    @Test
    fun `tells who was invited by whom`() =
        test { library ->
            on("GET /api/libraries/shared/invitations", "[${invitation(7)}]")
            library.refresh()
            val made = Instant.parse(trashed).toEpochMilli()
            assertEquals(
                listOf(LibraryInvitation(id(7), User(ME, "Anna"), User(BEN, "Ben"), made)),
                library.household.invitations.first(),
            )
        }

    @Test
    fun `a notice tells what is still in the trash and what is gone for good`() =
        test { library ->
            on("GET /api/me/notices", notices(notice(7, listOf(2, 3), deleted = 1, previews = listOf(3))))
            library.refresh()

            val notice =
                library.household
                    .told()
                    .entries
                    .single()
            assertEquals(listOf("Ben") to 3, notice.trashedBy to notice.count)
            assertEquals(2, notice.inTrash.size)
            assertEquals("those the server shows come first", notice.inTrash, notice.previews.map(Cover::key))
            assertEquals(1, library.household.told().unseen)
            val trash = library.household.trashOf(id(7)).first()
            assertEquals(notice.inTrash.toSet(), (0 until trash.size).map(trash::key).toSet())
            assertEquals(
                0,
                library.household
                    .trashOf(id(8))
                    .first()
                    .size,
            )
        }

    @Test
    fun `a photo restored on the phone leaves its notice at once, and an empty notice goes`() =
        test { library ->
            on("GET /api/me/notices", notices(notice(7, listOf(2), deleted = 1), notice(8, listOf(3))))
            library.refresh()
            // Offline from here on.
            server.close()
            val (first, second) = library.household.told().entries

            library.change(Change.RESTORE, second.inTrash.toLongArray())
            assertEquals(
                listOf(id(7)),
                library.household.notices
                    .first { it?.entries?.size == 1 }
                    ?.entries
                    ?.map { it.id },
            )

            library.change(Change.RESTORE, first.inTrash.toLongArray())
            val left =
                library.household.notices
                    .first { it?.entries?.single()?.count == 1 }
                    ?.entries
                    ?.single()
            assertEquals("what was deleted for good stays told", 1 to 0, left?.deleted to left?.inTrash?.size)
        }

    @Test
    fun `reads every page and shows a notice that moved up meanwhile once`() =
        test { library ->
            val full = (100..199).map { notice(it, listOf(2)) }.toTypedArray()
            answers["GET /api/me/notices"] = { request ->
                when (request.url.queryParameter("offset")) {
                    "0" -> answer(200, notices(*full, hasMore = true))
                    "100" -> answer(200, notices(notice(199, listOf(2)), notice(200, listOf(2)), hasMore = true))
                    else -> answer(200, notices(hasMore = true))
                }
            }
            library.refresh()
            assertEquals(
                (100..200).map(::id),
                library.household
                    .told()
                    .entries
                    .map { it.id },
            )
        }

    @Test
    fun `tells of albums others shared, and marks them as seen like any notice`() =
        test { library ->
            fun shared(
                number: Int,
                role: String,
                seen: Boolean,
            ) = """
                {"id":"${id(number)}","albumId":"${id(number + 1)}","name":"Trip","owner":${user(BEN, "Ben")},
                 "role":"$role","createdAt":"$trashed","seenAt":${if (seen) "\"$trashed\"" else "null"}}
                """
            on(
                "GET /api/me/notices",
                """
                {"notices":[],"unseen":0,"hasMore":false,
                 "albums":[${shared(7, "contributor", seen = false)},${shared(5, "viewer", seen = true)}]}
                """,
            )
            library.refresh()

            val told = library.household.told()
            val at = Instant.parse(trashed).toEpochMilli()
            assertEquals(
                listOf(
                    AlbumNotice(id(7), id(8), "Trip", "Ben", canAdd = true, createdAt = at, isSeen = false),
                    AlbumNotice(id(5), id(6), "Trip", "Ben", canAdd = false, createdAt = at, isSeen = true),
                ),
                told.albums,
            )
            assertEquals(1, told.unseen)

            on("PUT /api/me/notice-settings", """{"trashed":false}""")
            answers.remove("GET /api/me/notices")
            library.household.setNoticesEnabled(false)
            assertEquals("that is about the trash alone", 1, library.household.told().unseen)
            on("POST /api/me/notices/seen", "", 204)
            library.household.markSeen(id(7))
            assertEquals(0, library.household.told().unseen)
        }

    @Test
    fun `tells of what guests sent, and marks it as seen like any notice`() =
        test { library ->
            on(
                "GET /api/me/notices",
                """
                {"notices":[],"unseen":0,"hasMore":false,"guests":[
                 {"id":"${id(7)}","count":12,"guestName":"Mia","others":true,"album":null,
                  "expiresAt":"2026-12-27T10:00:00Z","updatedAt":"$trashed","seenAt":null},
                 {"id":"${id(8)}","count":1,"guestName":"Tom","others":false,"album":"Lake","expiresAt":null,
                  "updatedAt":"$trashed","seenAt":"$trashed"}]}
                """,
            )
            library.refresh()

            val told = library.household.told()
            val at = Instant.parse(trashed).toEpochMilli()
            val ends = Instant.parse("2026-12-27T10:00:00Z").toEpochMilli()
            assertEquals(
                listOf(
                    GuestNotice(id(7), 12, "Mia", others = true, album = null, ends, at, isSeen = false),
                    GuestNotice(id(8), 1, "Tom", others = false, album = "Lake", null, at, isSeen = true),
                ),
                told.guests,
            )
            assertEquals(1, told.unseen)
            on("POST /api/me/notices/seen", "", 204)
            answers.remove("GET /api/me/notices")
            library.household.markSeen(id(7))
            assertEquals(0, library.household.told().unseen)
        }

    @Test
    fun `a fetch from before the user saw a notice does not bring it back unseen`() =
        test { library ->
            on("GET /api/me/notices", notices(notice(7, listOf(2))))
            library.refresh()
            on("POST /api/me/notices/seen", "", 204)

            val asking = CountDownLatch(1)
            val answering = CountDownLatch(1)
            answers["GET /api/me/notices"] = {
                asking.countDown()
                answering.await()
                on("GET /api/me/notices", notices(notice(7, listOf(2), seen = true)))
                answer(200, notices(notice(7, listOf(2))))
            }
            val under = library.async { library.refresh() }
            asking.await()
            val seen = library.async { library.household.markSeen(id(7)) }
            library.household.notices.first { it?.unseen == 0 }
            answering.countDown()
            under.await()
            assertEquals("the fetch that began before is dropped", 0, library.household.told().unseen)
            seen.await()
            assertEquals(0, library.household.told().unseen)
            assertEquals("POST /api/me/notices/seen" to """{"noticeIds":["${id(7)}"]}""", asked.single())
        }

    private fun <T> Library.async(block: suspend () -> T) =
        kotlinx.coroutines.CoroutineScope(Dispatchers.IO).async { block() }

    @Test
    fun `turning notices off marks all as seen and turning them on tells of none again`() =
        test { library ->
            on("GET /api/me/notices", notices(notice(7, listOf(2))))
            library.refresh()
            answers["PUT /api/me/notice-settings"] = { request ->
                on("GET /api/me/notice-settings", request.body?.utf8().orEmpty())
                on("GET /api/me/notices", notices(notice(7, listOf(2), seen = true)))
                answer(200, request.body?.utf8().orEmpty())
            }
            library.household.setNoticesEnabled(false)
            assertEquals(false to 0, library.household.told().let { it.enabled to it.unseen })
            library.household.setNoticesEnabled(true)
            assertEquals(true to 0, library.household.told().let { it.enabled to it.unseen })
        }

    @Test
    fun `accepting an invitation makes the user a member by the time it is done`() =
        test { library ->
            on("GET /api/sync", page(users = everyone, libraries = listOf(library())))
            on("GET /api/libraries/shared/invitations", "[${invitation(7)}]")
            library.refresh()
            assertNull(library.household.sharedLibrary.first())
            answers["POST /api/libraries/shared/invitations/${id(7)}/accept"] = {
                on("GET /api/libraries/shared/invitations", "[]")
                sync()
                answer(200, library(SHARED, "shared", everyone))
            }

            library.household.accept(id(7))

            assertEquals(
                SHARED,
                library.household.sharedLibrary
                    .first()
                    ?.id,
            )
            assertEquals(emptyList<LibraryInvitation>(), library.household.invitations.first())
        }

    @Test
    fun `an answer to an invitation that is gone says so and keeps what was known`() =
        test { library ->
            on("GET /api/libraries/shared/invitations", "[${invitation(7)}]")
            library.refresh()
            val refused =
                assertThrows(ApiException.Refused::class.java) {
                    runBlocking { library.household.decline(id(7)) }
                }
            assertEquals("not_found", refused.code)
            assertEquals(
                1,
                library.household.invitations
                    .first()
                    ?.size,
            )
        }

    @Test
    fun `what the server refuses because it is out of date brings the phone up to date`() =
        test { library ->
            on("GET /api/libraries/shared/invitations", "[${invitation(7)}]")
            library.refresh()
            on("GET /api/libraries/shared/invitations", "[]")
            assertThrows(ApiException.Refused::class.java) { runBlocking { library.household.accept(id(7)) } }
            library.household.invitations.first { it?.isEmpty() == true }
        }

    @Test
    fun `an invited person is shown as such even when the sync after it fails`() =
        test { library ->
            library.refresh()
            on("POST /api/libraries/shared/invitations", invitation(8, user(BEN, "Ben"), user()), 201)
            answers.remove("GET /api/sync")
            library.household.invite(BEN)
            assertEquals(
                listOf("Ben"),
                library.household.invitations
                    .first()
                    ?.map { it.user.name },
            )
            assertEquals("""{"userId":"$BEN"}""", asked.single().second)
        }

    @Test
    fun `makes, names and leaves the shared library as the server wants it`() =
        test { library ->
            on("POST /api/libraries/shared", library(SHARED, "shared"), 201)
            on("PATCH /api/libraries/shared", library(SHARED, "shared"))
            on("POST /api/libraries/shared/leave", "", 204)
            library.household.create("Home")
            library.household.rename("Nest")
            library.household.leave(Keep.MINE)
            library.household.leave(Keep.EVERYTHING)
            assertEquals(
                listOf(
                    "POST /api/libraries/shared" to """{"name":"Home"}""",
                    "PATCH /api/libraries/shared" to """{"name":"Nest"}""",
                    "POST /api/libraries/shared/leave" to """{"keep":"mine"}""",
                    "POST /api/libraries/shared/leave" to """{"keep":"everything"}""",
                ),
                asked,
            )
        }

    @Test
    fun `reads and replaces the rules, with a day or without`() =
        test { library ->
            on(
                "GET /api/me/contribution-rules",
                """{"rules":[{"cameraOnly":true,"startDate":"2026-01-31"},{"cameraOnly":false}]}""",
            )
            on("PUT /api/me/contribution-rules", """{"rules":[]}""")
            val rules = listOf(ContributionRule(true, LocalDate.of(2026, 1, 31)), ContributionRule(false))
            assertEquals(rules, library.household.contributionRules())
            library.household.setContributionRules(rules)
            assertEquals(
                """{"rules":[{"cameraOnly":true,"startDate":"2026-01-31"},{"cameraOnly":false,"startDate":null}]}""",
                asked.single().second,
            )
        }

    @Test
    fun `offline all that needs the server fails at once and says so`() =
        test { library ->
            library.refresh()
            server.close()
            listOf<suspend () -> Unit>(
                { library.household.create("Home") },
                { library.household.contributionRules() },
                { library.household.markSeen(id(7)) },
                { library.household.users() },
            ).forEach { ask -> assertThrows(ApiException.Unreachable::class.java) { runBlocking { ask() } } }
            library.refresh()
            assertEquals(Problem.OFFLINE, library.status.value.problem)
        }

    @Test
    fun `a server without an answer about notices still syncs, and what was told stays`() =
        test { library ->
            on("GET /api/me/notices", notices(notice(7, listOf(2))))
            library.refresh()
            on("GET /api/me/notices", """{"error":"internal","message":""}""", 500)
            library.refresh()
            assertNull(library.status.value.problem)
            assertEquals(
                1,
                library.household
                    .told()
                    .entries.size,
            )
        }

    @Test
    fun `a device that was signed out notices it here as well`() =
        test { library ->
            on("GET /api/users", """{"error":"unauthenticated","message":""}""", 401)
            assertThrows(ApiException.Refused::class.java) { runBlocking { library.household.users() } }
            assertTrue(library.status.value.signedOut)
        }
}
