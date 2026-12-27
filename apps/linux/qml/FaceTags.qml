pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// Who is where on the photo in the viewer. Pointing at a face brings up its frame and a tag with its name, and so does
// `marked`; `named` shows all of them. Only the tags are buttons: on the face itself, a double click zooms and a drag
// moves the photo.
Item {
    id: root

    // As in AssetInfo.faces.
    required property var faces
    // Where the photo is.
    required property rect photo
    // The part of it that is free of controls.
    required property rect room
    property bool named: false
    // Whether pointing at a face shows who it is; off while the controls are hidden.
    property bool pointable: true
    // The face something else points at, and the one whose menu is open; empty for none.
    property string marked
    property string held
    // The face under the pointer, and the one whose tag is.
    property string pointed
    property string hoveredTag

    readonly property var seen: root.faces.filter(face => !face.cutAway)
    // Where the tags go while all of them show, by the id of the face.
    readonly property var placed: root.named ? FaceFrames.placeTags(root.seen.map(face => ({
        id: face.id,
        frame: root.frameOf(face),
        tag: root.sizeOf(root.textOf(face)),
        // Those with a name first, then those to confirm.
        rank: face.name !== "" ? 0 : face.suggested !== "" ? 1 : 2
    })).filter(face => root.isShown(face.frame)), root.bounds) : ({})
    readonly property rect stage: Qt.rect(0, 0, root.width, root.height)
    // Where tags go: over the photo and clear of the controls, unless the photo is only under them.
    readonly property rect bounds: {
        const visible = FaceFrames.within(root.photo, root.stage)
        const free = FaceFrames.within(visible, root.room)
        return free.width > 0 && free.height > 0 ? free : visible
    }

    // `tag` is what its menu is put beside.
    signal menuRequested(var face, Item tag)

    function textOf(face: var): string {
        return face.name !== "" ? face.name
             : face.suggested !== "" ? qsTr("Is this %1?").arg(face.suggestedName) : qsTr("Add name…")
    }

    // What the server found may reach beyond the edge of the photo.
    function frameOf(face: var): rect {
        return FaceFrames.within(FaceFrames.onPhoto(face.place, root.photo), root.photo)
    }

    function isShown(frame: rect): bool {
        const part = FaceFrames.within(frame, root.stage)
        return part.width > 0 && part.height > 0
    }

    function sizeOf(text: string): size {
        return Qt.size(Math.min(160, Math.ceil(metrics.advanceWidth(text)) + 1) + 20, Math.ceil(metrics.height) + 8)
    }

    function holds(box: rect, position: point, room: real): bool {
        return position.x >= box.x - room && position.x <= box.x + box.width + room
               && position.y >= box.y - room && position.y <= box.y + box.height + room
    }

    // A small face in front of or behind a large one stays within reach. The tag of the face pointed at counts as a
    // part of it, with the gap between them, so the pointer gets from one to the other.
    function point() {
        const position = hover.point.position
        if (!hover.hovered || !root.pointable || !root.enabled) {
            root.pointed = ""
            return
        }
        const current = root.seen.find(face => face.id === root.pointed)
        if (current !== undefined) {
            const tag = FaceFrames.tagBeside(root.frameOf(current), root.sizeOf(root.textOf(current)), root.bounds)
            if (root.holds(tag, position, 8))
                return
        }
        let found = null
        let smallest = Infinity
        for (const face of root.seen) {
            const frame = root.frameOf(face)
            if (frame.width * frame.height < smallest && root.holds(frame, position, 0)) {
                found = face
                smallest = frame.width * frame.height
            }
        }
        root.pointed = found?.id ?? ""
    }

    onPointableChanged: root.point()
    onEnabledChanged: root.point()
    onPhotoChanged: root.point()
    onFacesChanged: {
        root.hoveredTag = ""
        root.point()
    }

    Accessible.role: Accessible.Grouping
    Accessible.name: qsTr("People in this photo")

    FontMetrics {
        id: metrics
        font.family: Application.font.family
        font.pixelSize: 13
        font.weight: Font.Medium
    }

    HoverHandler {
        id: hover
        onPointChanged: root.point()
        onHoveredChanged: root.point()
    }

    Repeater {
        model: root.seen

        Item {
            id: entry
            required property var modelData
            required property int index
            readonly property string face: entry.modelData.id
            readonly property rect frame: root.frameOf(entry.modelData)
            readonly property bool chosen: [root.pointed, root.marked, root.held].includes(entry.face)
            // Undefined where there is no room for the tag.
            readonly property var spot: root.placed[entry.face]
            readonly property bool tagged: entry.chosen || entry.spot !== undefined || tag.activeFocus

            visible: root.isShown(entry.frame)
            z: entry.chosen || tag.activeFocus ? 1 : 0

            FaceFrame {
                objectName: "frame"
                x: entry.frame.x
                y: entry.frame.y
                width: entry.frame.width
                height: entry.frame.height
                dashed: entry.modelData.name === ""
                strokeWidth: entry.chosen ? 2.5 : 1.5
                opacity: root.named || entry.chosen ? 1 : 0
                visible: opacity > 0
                Behavior on opacity { NumberAnimation { duration: 120 } }
            }

            AbstractButton {
                id: tag
                objectName: "tag"
                readonly property rect place: entry.spot
                    ?? FaceFrames.tagBeside(entry.frame, root.sizeOf(text), root.bounds)
                x: Math.round(place.x)
                y: Math.round(place.y)
                // Hidden it still takes the focus, which brings it up, but no clicks.
                width: entry.tagged ? place.width : 0
                height: entry.tagged ? place.height : 0
                visible: root.named || entry.chosen
                opacity: entry.tagged ? 1 : 0
                hoverEnabled: true
                focusPolicy: root.named ? Qt.TabFocus : Qt.NoFocus
                padding: 0
                text: root.textOf(entry.modelData)
                Accessible.name: entry.modelData.name === "" && entry.modelData.suggested === ""
                                 ? qsTr("Add name, face %L1 of %L2").arg(entry.index + 1).arg(root.seen.length) : text
                onHoveredChanged: {
                    if (tag.hovered)
                        root.hoveredTag = entry.face
                    else if (root.hoveredTag === entry.face)
                        root.hoveredTag = ""
                }
                onClicked: root.menuRequested(entry.modelData, tag)
                // The space bar closes the viewer otherwise.
                Keys.onShortcutOverride: event => {
                    event.accepted = [Qt.Key_Space, Qt.Key_Return, Qt.Key_Enter].includes(event.key)
                }
                Keys.onReturnPressed: tag.click()
                Keys.onEnterPressed: tag.click()

                contentItem: AppLabel {
                    leftPadding: 10
                    rightPadding: 10
                    text: tag.text
                    font: metrics.font
                    color: Theme.text
                    elide: Text.ElideRight
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                }

                background: Rectangle {
                    radius: height / 2
                    color: Qt.rgba(0, 0, 0, tag.hovered || tag.down || root.held === entry.face ? 0.85 : 0.62)
                    border.width: tag.visualFocus ? 2 : 1
                    border.color: tag.visualFocus ? Theme.accent : Qt.rgba(1, 1, 1, 0.18)
                }
            }
        }
    }
}
