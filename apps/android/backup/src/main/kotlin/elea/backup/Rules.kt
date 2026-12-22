package elea.backup

import kotlinx.serialization.Serializable

/** Where the phone's own camera app keeps its photos and videos. */
public const val CAMERA_FOLDER: String = "DCIM/Camera/"

@Serializable
public data class BackupSettings(
    val on: Boolean = false,
    /** The paths of the folders to back up. */
    val folders: Set<String> = setOf(CAMERA_FOLDER),
    val photosOverMobile: Boolean = false,
    val videosOverMobile: Boolean = false,
    val onlyWhileCharging: Boolean = false,
    /** The user accepted that files go up without their position while the app may not read it. */
    val withoutLocations: Boolean = false,
)

public enum class Network { NONE, UNMETERED, MOBILE, ROAMING }

public data class DeviceState(
    val network: Network,
    val charging: Boolean,
    val batterySaver: Boolean,
)

/** Why nothing is uploaded at the moment. */
public enum class Waiting {
    SIGNED_OUT,
    MEDIA_ACCESS,
    LOCATION_ACCESS,

    /** The server is on the local network, which the app may not connect to. */
    LOCAL_NETWORK,
    NETWORK,
    WIFI,
    ROAMING,
    CHARGING,
    BATTERY_SAVER,

    /** The server did not answer or asked to come back later. */
    SERVER,

    /** Everything is met; Android has yet to give the app its turn. */
    TURN,
}

internal fun BackupSettings.overMobile(kind: MediaKind): Boolean =
    when (kind) {
        MediaKind.PHOTO -> photosOverMobile
        MediaKind.VIDEO -> videosOverMobile
    }

/** What keeps files of [kind] from being uploaded in the state [device] is in, or null when nothing does. */
internal fun BackupSettings.hold(
    device: DeviceState,
    kind: MediaKind,
): Waiting? =
    when {
        device.network == Network.NONE -> Waiting.NETWORK
        device.network == Network.ROAMING -> Waiting.ROAMING
        device.network == Network.MOBILE && !overMobile(kind) -> Waiting.WIFI
        onlyWhileCharging && !device.charging -> Waiting.CHARGING
        device.batterySaver -> Waiting.BATTERY_SAVER
        else -> null
    }

/** What only the user can put right, or null when the backup may read what it is meant to. */
internal fun BackupSettings.missing(access: MediaAccess): Waiting? =
    when {
        !access.any -> Waiting.MEDIA_ACCESS
        !access.locations && !withoutLocations -> Waiting.LOCATION_ACCESS
        else -> null
    }
