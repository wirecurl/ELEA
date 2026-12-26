import QtQuick
import Elea

// The photo as it was before it was edited, to be seen in place of its edit. A photo that is its own original answers
// with a note. Whoever shows it decides when, once it is `ready`.
Image {
    id: root

    // Empty for none.
    property string photo
    // Another one of the same photo is another edit, which is there to be seen itself.
    property string picture
    // As Library.originals() returns it; undefined for none.
    property var known
    readonly property Peek peek: Peek { fixed: root.noting }
    readonly property list<string> sizes: root.known?.sizes ?? []
    // Whether the photo shows other than as it was taken.
    readonly property bool exists: root.sizes.length > 0 || root.known?.isOriginal === false
    // Which of the sizes is shown; the next when one cannot be loaded.
    property int attempt: 0
    readonly property string size: root.sizes[root.attempt] ?? ""
    // The file of a photo is large, so it is fetched only once it is asked for.
    property bool wanted: false
    readonly property bool ready: root.peek.on && root.size !== "" && root.status === Image.Ready
    readonly property bool loading: root.peek.on && root.size !== "" && !root.ready
    readonly property bool noting: root.peek.on && root.size === ""
    // The height is one pixel at least.
    readonly property real aspect: root.implicitHeight > 0 ? root.implicitWidth / root.implicitHeight : 1.5
    readonly property string note: {
        if (!root.peek.on)
            return ""
        if (root.ready)
            return root.known.isOriginal && root.attempt === 0 ? qsTr("Original") : qsTr("Without the edit")
        if (root.loading)
            return qsTr("Loading the original…")
        if (root.sizes.length > 0)
            return qsTr("The original can’t be loaded right now.")
        return root.exists ? qsTr("The original is in a format that can’t be shown on this computer.")
                           : qsTr("This is the original, nothing is edited.")
    }

    // Where a point of the edited picture is in this one, both in parts of the picture.
    function inOriginal(spot: point): point {
        const at = root.known?.map?.times(Qt.vector3d(spot.x, spot.y, 0)) ?? spot
        return Qt.point(at.x, at.y)
    }

    function inEdited(spot: point): point {
        const at = root.known?.map?.inverted().times(Qt.vector3d(spot.x, spot.y, 0)) ?? spot
        return Qt.point(at.x, at.y)
    }

    // How wide the edited picture is in widths of this one, by what it shows around a point of it: a perspective does not
    // enlarge all of a photo alike.
    function shareAt(spot: point): real {
        const reach = 0.01
        const from = root.inOriginal(Qt.point(spot.x - reach, spot.y))
        const to = root.inOriginal(Qt.point(spot.x + reach, spot.y))
        return Math.hypot(to.x - from.x, (to.y - from.y) / root.aspect) / (2 * reach)
    }

    function forget() {
        root.peek.end()
        root.attempt = 0
        root.wanted = false
    }

    source: root.size !== "" && (root.wanted || root.size === "unedited") ? Library.imageSource(Number(root.photo), root.size) : ""
    asynchronous: true
    fillMode: Image.PreserveAspectCrop

    onPhotoChanged: root.forget()
    onPictureChanged: root.forget()
    onStatusChanged: if (status === Image.Error) root.attempt += 1

    Connections {
        target: root.peek
        function onOnChanged() {
            if (!root.peek.on)
                return
            // What failed before gets another try.
            if (root.size === "")
                root.attempt = 0
            root.wanted = true
        }
    }

    // The note that nothing else can be shown is there for a moment.
    Timer {
        interval: 3000
        running: root.noting
        onTriggered: root.peek.end()
    }
}
