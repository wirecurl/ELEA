package elea.android.ui.library

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.ArchiveRoute
import elea.android.ui.CollectionsRoute
import elea.android.ui.FavouritesRoute
import elea.android.ui.GuestsRoute
import elea.android.ui.HiddenRoute
import elea.android.ui.LibraryRoute
import elea.android.ui.Nav
import elea.android.ui.NoticesRoute
import elea.android.ui.PeopleRoute
import elea.android.ui.PlacesRoute
import elea.android.ui.Route
import elea.android.ui.SettingsRoute
import elea.android.ui.SharedLibraryRoute
import elea.android.ui.TrashRoute
import elea.android.ui.components.GroupRow
import elea.android.ui.components.Initials
import elea.android.ui.components.NewsBadge
import elea.android.ui.components.Page
import elea.android.ui.components.RowGroup
import elea.android.ui.components.pageScroll
import elea.android.ui.guests.GuestsRow
import elea.android.ui.guests.concerns
import elea.android.ui.household.InvitationRow
import elea.android.ui.household.rememberReceived
import elea.android.ui.household.rememberUnseen
import elea.core.SessionState
import elea.store.Library
import kotlinx.coroutines.flow.filter

private enum class Shelf(
    val route: Route,
    @StringRes val label: Int,
    @DrawableRes val icon: Int,
) {
    Favourites(FavouritesRoute, R.string.favourites, R.drawable.lucide_heart),
    Collections(CollectionsRoute, R.string.collections, R.drawable.lucide_gallery_vertical_end),
    People(PeopleRoute, R.string.people, R.drawable.lucide_user),
    Places(PlacesRoute, R.string.places, R.drawable.lucide_map_pin),
    Archive(ArchiveRoute, R.string.archive, R.drawable.lucide_archive),
    Trash(TrashRoute, R.string.trash, R.drawable.lucide_trash),

    // Always there and without a number, or it would tell that something is hidden.
    Hidden(HiddenRoute, R.string.hidden, R.drawable.lucide_eye_off),
}

/** What lies beside the photos and albums, and the way to the account and the settings. */
@Composable
fun LibraryPage(
    library: Library,
    account: SessionState.SignedIn,
    nav: Nav,
) {
    val list = rememberLazyListState()
    val shared by library.household.sharedLibrary.collectAsStateWithLifecycle(null)
    val invitations by rememberReceived(library)
    val notices by library.household.notices.collectAsStateWithLifecycle(null)
    val unseen by rememberUnseen(library)
    val guests by library.guests.summary.collectAsStateWithLifecycle()
    LaunchedEffect(nav, list) {
        nav.reselected.filter { it == LibraryRoute }.collect { list.animateScrollToItem(0) }
    }
    Page(stringResource(R.string.library), list.pageScroll()) { covered ->
        LazyColumn(Modifier.fillMaxSize(), list, covered) {
            if (invitations.isNotEmpty()) {
                item {
                    InvitationRow(invitations, Modifier.padding(bottom = 16.dp)) { nav.open(SharedLibraryRoute) }
                }
            }
            item {
                RowGroup {
                    Shelf.entries.forEach {
                        GroupRow(stringResource(it.label), icon = it.icon) { nav.open(it.route) }
                    }
                    guests?.takeIf { it.concerns }?.let { GuestsRow(it) { nav.open(GuestsRoute) } }
                }
            }
            item {
                RowGroup(label = stringResource(R.string.household)) {
                    val members = shared?.members?.size ?: 0
                    GroupRow(
                        shared?.name ?: stringResource(R.string.library_shared),
                        icon = R.drawable.lucide_users,
                        summary =
                            if (members == 0) {
                                stringResource(R.string.shared_none_summary)
                            } else {
                                pluralStringResource(R.plurals.shared_member_count, members, members)
                            },
                    ) { nav.open(SharedLibraryRoute) }
                    // Without a shared library there is nothing to tell but of albums and guests.
                    if (shared != null || notices?.let { it.albums.isNotEmpty() || it.guests.isNotEmpty() } == true) {
                        GroupRow(
                            stringResource(R.string.notices),
                            icon = R.drawable.lucide_bell,
                            trailing = { if (unseen > 0) NewsBadge(unseen) },
                        ) { nav.open(NoticesRoute) }
                    }
                }
            }
            item {
                RowGroup(label = stringResource(R.string.account_and_settings)) {
                    GroupRow(
                        account.me.name,
                        summary = account.api.server.host,
                        leading = { Initials(account.me.name) },
                    ) { nav.open(SettingsRoute) }
                }
            }
        }
    }
}
