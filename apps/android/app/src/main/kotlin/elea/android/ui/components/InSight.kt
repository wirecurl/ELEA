package elea.android.ui.components

import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier

/** Scrolls a row to what is chosen in it, also when it comes up with that out of sight. */
@Composable
fun Modifier.inSightWhen(isChosen: Boolean): Modifier {
    val place = remember { BringIntoViewRequester() }
    LaunchedEffect(isChosen) { if (isChosen) place.bringIntoView() }
    return bringIntoViewRequester(place)
}
