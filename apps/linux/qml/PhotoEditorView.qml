pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// Turns and crops a photo on the whole window. The file stays as it is.
FocusScope {
    id: root

    property alias editor: draft
    readonly property bool ready: draft.status === PhotoEditor.Status.Ready && picture.status === Image.Ready
    // Around the photo, so the handles at its edges can be taken.
    readonly property real margin: 32

    signal closed()
    // Undo is what Library.undoEdits() takes; empty when there is nothing to undo.
    signal saved(string text, string undo)

    // Closes unless something would be lost, which is asked about then.
    function leave() {
        if (draft.unsaved)
            discardDialog.open()
        else
            root.closed()
    }

    function save() {
        if (!root.ready)
            return
        const done = draft.save()
        // Otherwise the library told what is wrong, and nothing is lost.
        if (done === undefined)
            return
        if (done.count > 0)
            root.saved(done.plain ? qsTr("Back to the original.") : qsTr("Edit saved. The original stays as it is."), done.undo)
        root.closed()
    }

    // Whether the key did something.
    function take(event: var): bool {
        const plain = !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))
        const shift = Boolean(event.modifiers & Qt.ShiftModifier)
        if (event.key === Qt.Key_Escape)
            root.leave()
        else if (!root.ready)
            return false
        else if (event.matches(StandardKey.Undo))
            draft.undo()
        else if (event.matches(StandardKey.Redo) || (event.modifiers === Qt.ControlModifier && event.key === Qt.Key_Y))
            draft.redo()
        else if (event.matches(StandardKey.Save))
            root.save()
        else if (plain && event.key === Qt.Key_R)
            draft.turn(shift ? 3 : 1)
        else if (plain && !shift && event.key === Qt.Key_M)
            draft.mirror()
        else if (plain && !shift && event.key === Qt.Key_O) {
            if (!event.isAutoRepeat)
                comparing.press()
        } else
            return false
        return true
    }

    focus: true
    // Nothing else is done to photos meanwhile, whichever part has the focus.
    Keys.onShortcutOverride: event => event.accepted = true
    Keys.onPressed: event => event.accepted = root.take(event)
    Keys.onReleased: event => {
        if (event.key === Qt.Key_O && !event.isAutoRepeat)
            comparing.release()
    }
    // The key may come up over another window.
    Window.onActiveChanged: if (!Window.active) comparing.release()

    PhotoEditor {
        id: draft
        objectName: "editor"
        library: Library
        // What is changed has to be seen.
        onChanged: comparing.end()
    }

    Peek { id: comparing }

    // Nothing below takes the pointer.
    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.AllButtons
        // Out of a text field as well, which would keep the focus of the scope.
        onPressed: canvas.forceActiveFocus()
        onWheel: {}
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.surface
    }

    // Only tell how the keys of take() are called.
    Shortcut { id: undoKey; enabled: false; sequence: "Ctrl+Z" }
    Shortcut { id: redoKey; enabled: false; sequence: "Ctrl+Shift+Z" }
    Shortcut { id: saveKey; enabled: false; sequence: "Ctrl+S" }
    Shortcut { id: originalKey; enabled: false; sequence: "O" }

    component Tool: IconButton {
        implicitHeight: 44
        enabled: root.ready
    }

    RowLayout {
        id: header
        x: 16
        width: parent.width - 32
        height: Theme.headerHeight
        spacing: 4

        IconButton {
            objectName: "cancel"
            text: qsTr("Cancel")
            fill: Theme.control
            onClicked: root.leave()
        }
        Label {
            Layout.fillWidth: true
            text: qsTr("Edit photo")
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            color: Theme.text
            font.pixelSize: 17
            font.weight: Font.Bold
        }
        Tool {
            objectName: "undo"
            enabled: root.ready && draft.canUndo
            iconName: "undo"
            tip: qsTr("Undo (%1)").arg(undoKey.nativeText)
            onClicked: draft.undo()
        }
        Tool {
            objectName: "redo"
            enabled: root.ready && draft.canRedo
            iconName: "redo"
            tip: qsTr("Redo (%1)").arg(redoKey.nativeText)
            onClicked: draft.redo()
        }
        PeekButton {
            objectName: "compare"
            implicitHeight: 44
            enabled: root.ready
            peek: comparing
            key: originalKey.nativeText
            label: qsTr("Show the original")
            iconName: "compare"
            fill: comparing.on ? Theme.accent : "transparent"
        }
        Tool {
            objectName: "reset"
            enabled: root.ready && !draft.plain
            iconName: "reset"
            tip: qsTr("Back to the original")
            onClicked: draft.reset()
        }
        IconButton {
            objectName: "save"
            Layout.leftMargin: 8
            text: qsTr("Save")
            tip: qsTr("Save (%1)").arg(saveKey.nativeText)
            enabled: root.ready
            fill: enabled ? Theme.accent : Theme.control
            hoverFill: Qt.lighter(fill, 1.15)
            onClicked: root.save()
        }
    }

    Rectangle {
        id: canvas
        objectName: "canvas"
        readonly property size shown: comparing.on ? draft.photo : draft.frame
        // Pixels of the screen for each of the photo.
        readonly property real scaling: Math.max(0, Math.min((width - 2 * root.margin) / shown.width, (height - 2 * root.margin) / shown.height))

        anchors.left: parent.left
        anchors.right: panel.left
        anchors.top: header.bottom
        anchors.bottom: foot.top
        color: Theme.viewerBackground
        clip: true

        Item {
            anchors.centerIn: parent
            width: canvas.shown.width * canvas.scaling
            height: canvas.shown.height * canvas.scaling

            Image {
                id: picture
                objectName: "picture"
                anchors.centerIn: parent
                width: draft.photo.width * canvas.scaling
                height: draft.photo.height * canvas.scaling
                visible: root.ready && !comparing.on
                source: draft.picture
                mirror: draft.mirrored
                rotation: draft.turned
                asynchronous: true
                antialiasing: true
            }
            Image {
                objectName: "original"
                anchors.fill: parent
                visible: comparing.on
                source: draft.original
                asynchronous: true
            }
            CropFrame {
                objectName: "cropFrame"
                anchors.fill: parent
                visible: root.ready && !comparing.on
                editor: draft
                scaling: canvas.scaling
            }
        }

        BusyIndicator {
            anchors.centerIn: parent
            running: draft.status === PhotoEditor.Status.Loading
                     || (draft.status === PhotoEditor.Status.Ready && picture.status === Image.Loading)
        }

        Label {
            anchors.centerIn: parent
            width: Math.min(420, parent.width - 48)
            visible: draft.status === PhotoEditor.Status.Failed || picture.status === Image.Error
            text: draft.status === PhotoEditor.Status.Failed ? Library.describeLive(draft.problem)
                                                               : qsTr("The photo can’t be shown right now.")
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            color: Theme.secondaryText
            font.pixelSize: 15
        }

        PictureNote {
            objectName: "originalNote"
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 20
            maximumWidth: canvas.width - 32
            text: comparing.on ? qsTr("Original") : ""
        }
    }

    Label {
        id: foot
        anchors.left: parent.left
        anchors.right: panel.left
        anchors.bottom: parent.bottom
        leftPadding: 16
        rightPadding: 16
        topPadding: 9
        bottomPadding: 9
        text: !root.ready ? ""
              : [qsTr("%1 × %2 pixels").arg(draft.pixels.width).arg(draft.pixels.height),
                 draft.developed ? "" : qsTr("The look of this photo cannot be loaded, so its light and colour are not shown here.")]
                .filter(part => part !== "").join("  ·  ")
        wrapMode: Text.Wrap
        horizontalAlignment: Text.AlignHCenter
        color: Theme.secondaryText
        font.pixelSize: 13
        font.features: { "tnum": 1 }
    }

    ScrollView {
        id: panel
        anchors.right: parent.right
        anchors.top: header.bottom
        anchors.bottom: parent.bottom
        width: 312
        contentWidth: availableWidth
        enabled: root.ready

        CropControls {
            objectName: "cropControls"
            x: 20
            y: 20
            width: panel.availableWidth - 40
            editor: draft
        }
    }

    ConfirmDialog {
        id: discardDialog
        objectName: "discardDialog"
        title: qsTr("Discard your changes?")
        text: qsTr("The changes since you opened the editor are not saved.")
        acceptText: qsTr("Discard")
        destructive: true
        onAccepted: root.closed()
        onClosed: root.forceActiveFocus()
    }
}
