pragma ComponentBehavior: Bound
import QtQuick
import Elea

// Who is who on the photo in the viewer: names on it once asked for, until the viewer closes, and frames drawn around
// those the server did not find.
Item {
    id: root

    required property Viewer photoViewer
    // What is known about the photo in the viewer.
    required property AssetInfo info
    required property PersonActions actions
    required property Item blurSource
    required property Item backdrop
    property color tint
    // Immich knows no places of faces.
    property bool onElea: Library.backend === Library.Backend.Elea
    // Off in the trash, where a photo can only be looked at.
    property bool canChange: true
    // Whether the controls show, and the room they leave.
    property bool controlsVisible: true
    property real topInset: 0
    property real bottomInset: 0
    // The face the info panel points at, and the one whose menu is open; empty for none.
    property string marked
    property string held

    // Without a search for faces and without any found before, nothing of this appears.
    readonly property bool offered: root.onElea && root.photoViewer.active && !root.photoViewer.video
                                    && (Library.hasFaces || search.searching)
    readonly property bool canDraw: root.offered && root.canChange
    property bool named: false
    readonly property bool drawing: editor.active
    // The pointer is on a name, so what is under the photo does not see it move.
    readonly property bool overTag: tags.hoveredTag !== ""
    // The face whose frame is moved; null while one is drawn around somebody new.
    property var moving: null

    signal menuRequested(var face, Item tag)

    function toggleNames() {
        if (root.offered)
            root.named = !root.named
    }

    // Draws a frame around somebody, or moves that of a face.
    function draw(face: var) {
        if (!root.canDraw)
            return
        root.moving = face
        editor.active = true
    }

    function finish() {
        editor.active = false
        root.moving = null
    }

    function take(place: rect) {
        const geometry = root.info.geometry
        if (root.moving === null)
            root.actions.askNewFace(root.info.key, place, geometry, root.finish)
        else if (place === root.moving.place || root.actions.moveFace(root.moving, place, geometry))
            root.finish()
    }

    onOfferedChanged: {
        if (!root.offered) {
            root.named = false
            root.finish()
        }
    }
    onCanDrawChanged: if (!root.canDraw) root.finish()

    Connections {
        target: root.info
        function onKeyChanged() {
            root.finish()
        }
        // The photo was turned or cropped elsewhere, so the frame is around something else and is drawn anew.
        function onGeometryChanged() {
            if (!root.drawing)
                return
            const id = root.moving?.id
            const face = root.info.faces.find(face => face.id === id && !face.cutAway) ?? null
            root.finish()
            if (id === undefined || face !== null)
                root.draw(face)
        }
        function onFacesChanged() {
            if (root.moving !== null && !root.info.faces.some(face => face.id === root.moving.id))
                root.finish()
        }
    }

    People {
        id: search
        library: Library
        question: root.onElea && root.photoViewer.active && !Library.hasFaces ? People.Search : People.Nothing
    }

    FaceTags {
        id: tags
        objectName: "faceTags"
        anchors.fill: parent
        faces: root.info.faces
        photo: root.photoViewer.photoRect
        room: Qt.rect(8, root.topInset, root.width - root.photoViewer.rightInset - 16, root.height - root.topInset - root.bottomInset)
        named: root.named
        pointable: root.controlsVisible
        marked: root.marked
        held: root.held
        enabled: root.offered && root.photoViewer.settled && !root.drawing
        opacity: enabled ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.fast } }
        onMenuRequested: (face, tag) => root.menuRequested(face, tag)
    }

    Loader {
        id: editor
        anchors.fill: parent
        active: false
        focus: active

        sourceComponent: FaceEditor {
            objectName: "faceEditor"
            focus: true
            faces: root.info.faces.filter(face => face.id !== root.moving?.id)
            photo: root.photoViewer.photoRect
            place: root.moving?.place ?? Qt.rect(0, 0, 0, 0)
            acceptText: root.moving === null ? qsTr("Continue") : qsTr("Save")
            blurSource: root.blurSource
            backdrop: root.backdrop
            tint: root.tint
            rightInset: root.photoViewer.rightInset
            onAccepted: root.take(place)
            onCancelled: root.finish()
            Component.onCompleted: forceActiveFocus()
        }
    }
}
