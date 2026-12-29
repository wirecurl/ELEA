import QtQuick
import Elea

// A photo with all its pixels for the screen, and what there is to say about them.
FullPicture {
    id: root

    readonly property bool loads: root.status === FullPicture.Status.Loading
    // That they cannot be had is said for a while.
    readonly property string note: {
        if (root.loads)
            return qsTr("Loading full size")
        if (!root.missing.running)
            return ""
        return root.status === FullPicture.Status.Offline
             ? qsTr("The full size is on your server, which can’t be reached right now. This is the preview.")
             : qsTr("The full size couldn’t be loaded. This is the preview.")
    }
    readonly property Timer missing: Timer {
        interval: 6000
    }

    library: Library
    // About 200 megabytes, and a third of that for its smaller sizes.
    most: FullPicture.MostPixels
    scalable: true
    onChanged: {
        if (root.status === FullPicture.Status.Offline || root.status === FullPicture.Status.Failed)
            root.missing.restart()
        else
            root.missing.stop()
    }
}
