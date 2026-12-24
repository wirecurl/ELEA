pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// Edits a photo on the whole window. The file stays as it is.
FocusScope {
    id: root

    property alias editor: draft
    readonly property bool ready: draft.status === PhotoEditor.Status.Ready && picture.ready
    // Around the photo, so the handles at its edges can be taken.
    readonly property real margin: 32
    // What the panel shows, in the order of its tabs.
    enum Part { Crop, Light, Colour, Looks }
    property alias part: tabs.currentIndex
    // In the place of the controls.
    property bool historyShown: false
    readonly property bool cropping: root.part === PhotoEditorView.Part.Crop && !root.historyShown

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

    function copyColour() {
        note.say(draft.copyColour() ? qsTr("Light and colour copied. Paste them into another photo with %1.").arg(pasteKey.nativeText)
                                    : qsTr("This photo has no light and colour of its own to copy."))
    }

    function pasteColour() {
        if (!draft.pasteColour())
            note.say(qsTr("Copy light and colour from a photo first (%1).").arg(copyKey.nativeText))
    }

    // By a key, which goes on in what it opened.
    function toggleHistory() {
        root.historyShown = !root.historyShown
        if (root.historyShown)
            history.forceActiveFocus(Qt.TabFocusReason)
        else
            canvas.forceActiveFocus()
    }

    // Whether the key did something.
    function take(event: var): bool {
        const plain = !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))
        const shift = Boolean(event.modifiers & Qt.ShiftModifier)
        const letter = !shift && (plain || event.modifiers === Qt.ControlModifier)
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
        else if (plain && !shift && event.key === Qt.Key_H)
            root.toggleHistory()
        else if (letter && event.key === Qt.Key_C)
            root.copyColour()
        else if (letter && event.key === Qt.Key_V)
            root.pasteColour()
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
    Shortcut { id: historyKey; enabled: false; sequence: "H" }
    Shortcut { id: copyKey; enabled: false; sequence: "C" }
    Shortcut { id: pasteKey; enabled: false; sequence: "V" }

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
            objectName: "showHistory"
            iconName: "history"
            tip: qsTr("History (%1)").arg(historyKey.nativeText)
            fill: root.historyShown ? Theme.accent : "transparent"
            hoverFill: root.historyShown ? Qt.lighter(Theme.accent, 1.15) : Theme.controlHover
            Accessible.checkable: true
            Accessible.checked: root.historyShown
            onClicked: root.historyShown = !root.historyShown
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
            label: root.cropping ? qsTr("Show the original") : qsTr("Show it without light and colour")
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
        // All of the photo where it is cropped, else what is left of it.
        readonly property size shown: !root.cropping ? Qt.size(draft.crop.width, draft.crop.height)
                                      : comparing.on ? draft.photo : draft.frame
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
            clip: !root.cropping

            // The frame, of which only the crop is in view outside the crop's own part.
            Item {
                id: frame
                x: root.cropping ? (parent.width - width) / 2 : -draft.crop.x * canvas.scaling
                y: root.cropping ? (parent.height - height) / 2 : -draft.crop.y * canvas.scaling
                width: draft.frame.width * canvas.scaling
                height: draft.frame.height * canvas.scaling

                PhotoPreview {
                    id: picture
                    objectName: "picture"
                    anchors.centerIn: parent
                    width: draft.photo.width * canvas.scaling
                    height: draft.photo.height * canvas.scaling
                    visible: root.ready && !comparing.on
                    editor: draft
                    mirror: draft.mirrored
                    rotation: draft.turned
                    antialiasing: true
                    // Each pixel is developed once, whatever moves.
                    layer.enabled: ready
                    layer.textureSize: pixels
                    layer.smooth: true
                }
                Image {
                    objectName: "uncoloured"
                    anchors.fill: picture
                    visible: comparing.on && !root.cropping
                    source: draft.original
                    mirror: draft.mirrored
                    rotation: draft.turned
                    asynchronous: true
                    antialiasing: true
                }
            }
            Image {
                objectName: "original"
                anchors.fill: parent
                visible: comparing.on && root.cropping
                source: draft.original
                asynchronous: true
            }
            CropFrame {
                objectName: "cropFrame"
                anchors.fill: parent
                visible: root.ready && !comparing.on && root.cropping
                editor: draft
                scaling: canvas.scaling
            }
        }

        AppBusyIndicator {
            anchors.centerIn: parent
            running: draft.status === PhotoEditor.Status.Loading
                     || (draft.status === PhotoEditor.Status.Ready && !picture.ready)
        }

        Label {
            anchors.centerIn: parent
            width: Math.min(420, parent.width - 48)
            visible: draft.status === PhotoEditor.Status.Failed
            text: visible ? Library.describeLive(draft.problem) : ""
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            color: Theme.secondaryText
            font.pixelSize: 15
        }

        PictureNote {
            id: note

            property string said

            function say(text: string) {
                note.said = text
                saying.restart()
            }

            objectName: "originalNote"
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 20
            maximumWidth: canvas.width - 32
            text: !comparing.on ? note.said : root.cropping ? qsTr("Original") : qsTr("Without light and colour")

            Timer {
                id: saying
                interval: 4000
                onTriggered: note.said = ""
            }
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
                 draft.complete ? "" : qsTr("The look of this photo cannot be loaded, so it is not shown here.")]
                .filter(part => part !== "").join("  ·  ")
        wrapMode: Text.Wrap
        horizontalAlignment: Text.AlignHCenter
        color: Theme.secondaryText
        font.pixelSize: 13
        font.features: { "tnum": 1 }
    }

    ColumnLayout {
        id: panel
        anchors.right: parent.right
        anchors.top: header.bottom
        anchors.bottom: parent.bottom
        width: 340
        spacing: 0
        visible: !root.historyShown
        enabled: root.ready

        TabBar {
            id: tabs
            objectName: "parts"
            Layout.fillWidth: true
            Layout.leftMargin: 12
            Layout.rightMargin: 12
            background: null
            Accessible.name: qsTr("Parts of the editor")
            Keys.onLeftPressed: tabs.go(-1)
            Keys.onRightPressed: tabs.go(1)

            function go(by: int) {
                tabs.currentIndex = Math.max(0, Math.min(tabs.count - 1, tabs.currentIndex + by))
                tabs.currentItem.forceActiveFocus(Qt.TabFocusReason)
            }

            component Part: TabButton {
                id: tab
                implicitHeight: 40
                font.pixelSize: 14
                font.weight: tab.checked ? Font.DemiBold : Font.Normal

                contentItem: Label {
                    text: tab.text
                    font: tab.font
                    color: tab.checked ? Theme.text : Theme.secondaryText
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    elide: Text.ElideRight
                }
                background: Rectangle {
                    color: tab.hovered && !tab.checked ? Theme.control : "transparent"
                    radius: 10
                    border.width: tab.visualFocus ? 2 : 0
                    border.color: Theme.accent

                    Rectangle {
                        anchors.bottom: parent.bottom
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: parent.width - 20
                        height: 2
                        radius: 1
                        visible: tab.checked
                        color: Theme.accent
                    }
                }
            }

            Part { text: qsTr("Crop") }
            Part { text: qsTr("Light") }
            Part { text: qsTr("Colour") }
            Part { text: qsTr("Looks") }
        }
        Histogram {
            objectName: "histogram"
            Layout.fillWidth: true
            Layout.leftMargin: 20
            Layout.rightMargin: 20
            Layout.topMargin: 14
            visible: !root.cropping
            editor: draft
        }
        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.topMargin: 6
            currentIndex: root.part

            component Page: ScrollView {
                id: page

                // Scrolls no further than it takes to see all of an item.
                function show(item: Item) {
                    const view = page.contentItem as Flickable
                    const top = item.mapToItem(view.contentItem, 0, 0).y - page.slack
                    const bottom = top + item.height + 2 * page.slack
                    view.contentY = Math.max(0, Math.min(top, Math.max(view.contentY, bottom - view.height)))
                }

                // What the keys reach may be out of sight.
                Connections {
                    target: page.Window.window
                    function onActiveFocusItemChanged() {
                        const focused = page.Window.activeFocusItem
                        for (let item = focused; item !== null; item = item.parent) {
                            if (item === page.contentItem) {
                                page.show(focused)
                                return
                            }
                        }
                    }
                }

                // What the content may reach over its edges by; the view cuts off the rest.
                readonly property real slack: 8
                padding: 20 - slack
                contentWidth: availableWidth
            }

            Page {
                id: cropPage

                CropControls {
                    objectName: "cropControls"
                    x: cropPage.slack
                    y: x
                    width: cropPage.availableWidth - 2 * x
                    editor: draft
                }
            }
            Page {
                id: lightPage

                LightControls {
                    objectName: "lightControls"
                    x: lightPage.slack
                    y: x
                    width: lightPage.availableWidth - 2 * x
                    editor: draft
                }
            }
            Page {
                id: colourPage

                ColourControls {
                    objectName: "colourControls"
                    x: colourPage.slack
                    y: x
                    width: colourPage.availableWidth - 2 * x
                    editor: draft
                }
            }
            Page {
                id: lookPage

                LookControls {
                    objectName: "lookControls"
                    x: lookPage.slack
                    y: x
                    width: lookPage.availableWidth - 2 * x
                    editor: draft
                    active: root.part === PhotoEditorView.Part.Looks && !root.historyShown
                    onSaid: text => note.say(text)
                    onOpened: item => lookPage.show(item)
                }
            }
        }
    }

    HistoryPanel {
        id: history
        objectName: "historyPanel"
        anchors.fill: panel
        visible: root.historyShown
        enabled: root.ready
        editor: draft
        active: root.historyShown
        onClosed: root.historyShown = false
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
