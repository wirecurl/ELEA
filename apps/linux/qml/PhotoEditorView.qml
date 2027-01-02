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
    enum Part { Looks, Crop, Light, Colour, Detail, Masks, Retouch }
    property alias part: tabs.currentIndex
    // An older server refuses these settings; those a photo has already are kept and drawn.
    property bool detailed: Library.drawsDetail
    property bool grained: Library.drawsGrain
    property bool refining: Library.drawsNoise
    property bool tilting: Library.drawsPerspective
    property bool masking: Library.drawsMasks
    property bool maskColours: Library.drawsMaskColours
    property bool maskShapes: Library.drawsMaskShapes
    // Whether the server finds the subject of a photo, its sky and each person in it for masks, or the user could have it do
    // so. What it said last counts while it is out of reach.
    property bool subjects: Library.findsSubjects
    property bool sky: Library.findsSky
    property bool persons: Library.findsPersons
    property bool missesSubjects: Library.missesSubjects
    property bool missesSky: Library.missesSky
    property bool missesPersons: Library.missesPersons
    property bool retouching: Library.drawsSpots
    property bool eyes: Library.drawsEyes
    property bool naming: Library.keepsVersions
    // In the place of the controls.
    property bool historyShown: false
    readonly property bool cropping: root.part === PhotoEditorView.Part.Crop && !root.historyShown
    readonly property bool retouchShown: root.part === PhotoEditorView.Part.Retouch && !root.historyShown
    // Whether a click there corrects a red eye instead of covering a spot.
    property bool eyeing: false
    readonly property bool eyesShown: root.retouchShown && root.eyeing
    // Whether something is being looked for that is to be part of the edit.
    readonly property bool searching: spotTool.searching || redEyeTool.searching
    // Whether the next click on the photo says what is grey in it.
    property bool picking: false
    // The same for the colour that the chosen mask is to be left in.
    property bool tinting: false
    readonly property int chosenMask: maskTool.chosen
    // Whether one of the persons in the photo is to be chosen for a mask, and whether that or they are looked for.
    readonly property bool choosing: maskTool.choosing
    readonly property bool asksWho: root.choosing
                                    || maskTool.search === MaskTool.Search.Running && maskTool.sought === MaskTool.Kind.Person
    // Who of them the pointer or the keys are at; -1 for nobody.
    readonly property int pointedPerson: !root.choosing ? -1 : personStage.at >= 0 ? personStage.at : personChoice.at
    // Whether a drag over the photo changes the colour ranges of what it begins on, and the names of those it last did.
    property bool aiming: false
    property string aimedAt: ""
    // How far the pointer goes for one step of them.
    readonly property int aimingStep: 2
    readonly property string told: note.said !== "" ? note.said
                                 : root.picking ? qsTr("Click something that should be grey.")
                                 : root.tinting ? qsTr("Click the colour in the photo that the mask is to be left in.")
                                 : !root.aiming ? ""
                                 : root.aimedAt !== "" ? root.aimedAt : qsTr("Drag a colour in the photo up or down.")
    // Whether it is to be saved as soon as something was found for what was set last.
    property bool saving: false

    signal closed()
    // Undo is what Library.undoEdits() takes; empty when there is nothing to undo.
    signal saved(string text, string undo)
    // Undo is what Library.restoreVersion() takes.
    signal versionDropped(string text, string undo)

    // Closes unless something would be lost, which is asked about then.
    function leave() {
        if (draft.unsaved || root.searching)
            discardDialog.open()
        else
            root.closed()
    }

    function save() {
        if (!root.ready)
            return
        root.saving = root.searching
        if (root.saving)
            return
        const done = draft.save()
        // Otherwise the library told what is wrong, and nothing is lost.
        if (done === undefined)
            return
        if (done.count > 0)
            root.saved(done.plain ? qsTr("Back to the original.") : qsTr("Edit saved. The original stays as it is."), done.undo)
        root.closed()
    }

    // Asks for a name to save under, unless that would change nothing.
    function askVersion() {
        const names = kept.saving(draft)
        if (draft.plain) {
            note.say(qsTr("The photo already is as it was."))
        } else if (names.own !== "" && !draft.unsaved) {
            note.say(qsTr("Already kept as “%1”.").arg(names.own))
        } else {
            note.say("")
            saveVersionDialog.own = names.own
            saveVersionDialog.keepsEarlier = names.isEarlierUnnamed
            saveVersionDialog.name = names.suggested
            saveVersionDialog.open()
        }
    }

    function saveVersion(name: string, earlier: string) {
        const done = draft.save(name, earlier)
        if (done === undefined)
            return
        root.saved(qsTr("Saved as “%1”.").arg(name), done.undo)
        root.closed()
    }

    function undo() {
        // What is still being looked for is no step yet.
        if (!root.askNobody() && !redEyeTool.dropLast() && !spotTool.dropLast())
            draft.undo()
    }

    // Whether there was somebody to choose, or to be looked for.
    function askNobody(): bool {
        const asked = root.asksWho
        if (asked)
            maskTool.stopSearch()
        return asked
    }

    // One of the tools looks for nothing more, and what it did last is `done`.
    function goOn(done: bool) {
        // Else why it is not would never be read.
        root.saving = root.saving && done
        // The view goes away by it. `searching` may not know yet.
        if (root.saving && !spotTool.searching && !redEyeTool.searching)
            Qt.callLater(root.save)
    }

    function copyColour() {
        note.say(draft.copyColour() ? qsTr("Light and colour copied. Paste them into another photo with %1.").arg(pasteKey.nativeText)
                                    : qsTr("This photo has no light and colour of its own to copy."))
    }

    function pasteColour() {
        if (!draft.pasteColour())
            note.say(qsTr("Copy light and colour from a photo first (%1).").arg(copyKey.nativeText))
    }

    // By a key, which leads to where the button for it is.
    function togglePicking() {
        const wasPicking = root.picking
        root.historyShown = false
        root.part = PhotoEditorView.Part.Colour
        root.picking = !wasPicking
    }

    // At a point of the frame.
    function pick(at: point) {
        const picked = root.tinting ? maskTool.pickColour(at) : draft.pickWhite(at)
        // Another place may do.
        if (picked === PhotoEditor.Picked.TooBright)
            note.say(qsTr("Too bright there: its colour is lost. Try somewhere darker."))
        else if (picked === PhotoEditor.Picked.TooDark)
            note.say(qsTr("Too dark there to tell its colour. Try somewhere brighter."))
        else if (picked === PhotoEditor.Picked.TooColourful)
            note.say(qsTr("Too colourful there. Try something grey or white."))
        if (picked !== PhotoEditor.Picked.Done)
            return
        if (root.tinting)
            maskTool.showsArea = true
        root.stopPicking()
    }

    // Whether there is a colour at a point of the frame, whose ranges are then held.
    function aim(at: point): bool {
        const ranges = draft.aim(at, colourControls.part)
        root.aimedAt = ranges.map(range => colourControls.ranges[range].label).join(", ")
        note.say(ranges.length > 0 ? "" : qsTr("There is too little colour there."))
        if (ranges.length > 0)
            colourControls.range = ranges[0]
        return ranges.length > 0
    }

    function removeMask() {
        root.tinting = false
        maskTool.remove()
        // Its handles and buttons may go with it, and the keys with the focus on them.
        canvas.forceActiveFocus()
    }

    // The chosen one, which is all of the mask where that has no other.
    function removeShape() {
        root.tinting = false
        maskTool.removeShape()
        canvas.forceActiveFocus()
    }

    // Whether the key did something to the masks.
    function takeForMasks(event: var): bool {
        if (event.modifiers & ~Qt.KeypadModifier || root.choosing)
            return false
        const chosen = maskTool.chosen >= 0
        if (event.key === Qt.Key_Delete && chosen && !maskTool.begins)
            root.removeShape()
        else if (event.key === Qt.Key_B && !chosen)
            maskTool.beginBrush()
        else if (event.key === Qt.Key_B && maskTool.kind !== MaskTool.Kind.Brush)
            maskTool.painting = !maskTool.painting
        else if (!maskTool.painting)
            return false
        else if (event.key === Qt.Key_X && !maskTool.begins && !maskTool.beginsShape)
            maskTool.erasing = !maskTool.erasing
        else if (event.key === Qt.Key_Comma || event.key === Qt.Key_Period)
            maskTool.brushSize += event.key === Qt.Key_Comma ? -5 : 5
        else
            return false
        return true
    }

    // A spot, or the correction of an eye.
    function removeRetouching() {
        if (root.eyeing)
            redEyeTool.remove(false)
        else
            spotTool.remove(false)
        canvas.forceActiveFocus()
    }

    // The same for the eyes.
    function takeForEyes(event: var): bool {
        if ((event.modifiers & ~Qt.KeypadModifier) || event.key !== Qt.Key_Delete || redEyeTool.chosen < 0)
            return false
        root.removeRetouching()
        return true
    }

    // And for the spots.
    function takeForSpots(event: var): bool {
        const plain = !(event.modifiers & ~(Qt.KeypadModifier | Qt.ShiftModifier))
        const move = (right, down) => spotTool.nudge(right, down, Boolean(event.modifiers & Qt.ShiftModifier))
        if (!plain)
            return false
        if (event.key === Qt.Key_Comma || event.key === Qt.Key_Period) {
            spotTool.resize(spotTool.size + (event.key === Qt.Key_Comma ? -5 : 5))
            spotTool.settleSize()
            return true
        }
        if (spotTool.chosen < 0)
            return false
        if (event.key === Qt.Key_Delete)
            root.removeRetouching()
        else if (event.key === Qt.Key_Left)
            move(-1, 0)
        else if (event.key === Qt.Key_Right)
            move(1, 0)
        else if (event.key === Qt.Key_Up)
            move(0, -1)
        else if (event.key === Qt.Key_Down)
            move(0, 1)
        else
            return false
        return true
    }

    // And for the magnifier, which the arrow keys move.
    function takeForMagnifier(event: var): bool {
        if (event.modifiers & ~(Qt.KeypadModifier | Qt.ShiftModifier))
            return false
        const step = event.modifiers & Qt.ShiftModifier ? 4 : 1
        const right = event.key === Qt.Key_Right ? step : event.key === Qt.Key_Left ? -step : 0
        const down = event.key === Qt.Key_Down ? step : event.key === Qt.Key_Up ? -step : 0
        return (right !== 0 || down !== 0) && magnifier.move(right, down)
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
        if (event.key === Qt.Key_Escape && (root.picking || root.aiming || root.tinting))
            root.stopPicking()
        else if (event.key === Qt.Key_Escape && (maskTool.search === MaskTool.Search.Running || root.choosing))
            maskTool.stopSearch()
        else if (event.key === Qt.Key_Escape)
            root.leave()
        else if (!root.ready)
            return false
        else if (root.part === PhotoEditorView.Part.Masks && !root.historyShown && root.takeForMasks(event))
            return true
        else if (root.retouchShown && (root.eyeing ? root.takeForEyes(event) : root.takeForSpots(event)))
            return true
        else if (root.takeForMagnifier(event))
            return true
        else if (event.matches(StandardKey.Undo))
            root.undo()
        else if (event.matches(StandardKey.Redo) || (event.modifiers === Qt.ControlModifier && event.key === Qt.Key_Y))
            draft.redo()
        else if (event.matches(StandardKey.Save))
            root.save()
        else if (plain && event.key === Qt.Key_R)
            draft.turn(shift ? 3 : 1)
        else if (plain && !shift && event.key === Qt.Key_M)
            draft.mirror()
        else if (plain && !shift && event.key === Qt.Key_A)
            cropControls.level()
        else if (plain && !shift && event.key === Qt.Key_W)
            root.togglePicking()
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

    function stopPicking() {
        root.picking = false
        root.aiming = false
        root.tinting = false
    }

    onChosenMaskChanged: root.tinting = false

    onChoosingChanged: {
        // What had the focus is gone.
        if (!root.choosing && root.part === PhotoEditorView.Part.Masks && !root.historyShown)
            canvas.forceActiveFocus()
    }

    onPickingChanged: {
        note.say("")
        if (root.picking)
            root.aiming = false
    }
    onAimingChanged: {
        note.say("")
        root.aimedAt = ""
        if (root.aiming)
            root.picking = false
    }
    onTintingChanged: note.say("")
    onPartChanged: {
        root.stopPicking()
        if (root.part !== PhotoEditorView.Part.Masks)
            root.askNobody()
    }
    onEyesShownChanged: if (!root.eyesShown) eyePicture.kept = false
    onHistoryShownChanged: {
        root.stopPicking()
        if (root.historyShown)
            root.askNobody()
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
        unretouched: comparing.on && root.retouchShown
        // What is changed has to be seen.
        onEdited: comparing.end()
    }

    PhotoVersions {
        id: kept
        objectName: "versions"
        library: Library
        key: draft.key
    }

    MaskTool {
        id: maskTool
        objectName: "maskTool"
        editor: draft
        active: root.part === PhotoEditorView.Part.Masks && !root.historyShown && !comparing.on
    }

    Improvements {
        id: improving
        objectName: "improvements"
        editor: draft
        findsSky: root.sky
        findsPersons: root.persons
        active: root.part === PhotoEditorView.Part.Looks && !root.historyShown
        onRearranged: maskTool.stopJoining()
    }

    SpotTool {
        id: spotTool
        objectName: "spotTool"
        editor: draft
        active: root.retouchShown && !root.eyeing && !comparing.on
        scaling: canvas.scaling
        onSearchingChanged: {
            if (!spotTool.searching)
                root.goOn(spotTool.notice !== SpotTool.Notice.NoPatch && spotTool.notice !== SpotTool.Notice.Full)
        }
    }

    EyeTool {
        id: redEyeTool
        objectName: "eyeTool"
        editor: draft
        picture: eyePicture
        active: root.eyesShown && !comparing.on
        scaling: canvas.scaling
        onSearchingChanged: {
            if (!redEyeTool.searching)
                root.goOn(redEyeTool.notice === EyeTool.Notice.Nothing)
        }
    }

    FullPicture {
        id: eyePicture
        objectName: "eyePicture"

        // The second eye mostly is as small as the first one, so it stays until something else is done.
        property bool kept: false
        readonly property bool needed: redEyeTool.needsFile

        library: Library
        key: eyePicture.needed || eyePicture.kept ? draft.key : -1
        unedited: true
        shape: Qt.size(draft.photo.width, draft.photo.height)
        wide: draft.wide
        onNeededChanged: if (eyePicture.needed) eyePicture.kept = root.eyesShown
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
    Shortcut { id: paintKey; enabled: false; sequence: "B" }
    Shortcut { id: deleteKey; enabled: false; sequence: "Del" }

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
            implicitHeight: 44
            iconName: "close"
            tip: qsTr("Cancel")
            onClicked: root.leave()
        }
        AppLabel {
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
            enabled: root.ready && (draft.canUndo || root.searching || root.asksWho)
            iconName: "undo"
            tip: qsTr("Undo (%1)").arg(undoKey.nativeText)
            onClicked: root.undo()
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
            label: root.cropping ? qsTr("Show the original")
                 : root.retouchShown ? qsTr("Show it without the retouching") : qsTr("Show it without light and colour")
            iconName: "compare"
            fill: comparing.on ? Theme.accent : "transparent"
        }
        Tool {
            id: moreButton
            objectName: "more"
            iconName: "more"
            tip: qsTr("More")
            ToolTip.visible: hovered && !moreMenu.visible
            onClicked: moreMenu.open()

            AppMenu {
                id: moreMenu
                objectName: "moreMenu"
                x: moreButton.width - width
                y: moreButton.height + 6

                AppMenuItem {
                    objectName: "saveVersion"
                    visible: root.naming
                    // What is still being looked for is not in it yet.
                    enabled: root.ready && !root.searching
                    iconName: "bookmark-plus"
                    text: qsTr("Save as new version…")
                    onTriggered: root.askVersion()
                }
                AppMenuItem {
                    objectName: "showHistory"
                    iconName: "history"
                    text: root.historyShown ? qsTr("Hide the history") : qsTr("Show the history")
                    hint: historyKey.nativeText
                    onTriggered: root.historyShown = !root.historyShown
                }
                AppMenuSeparator {}
                AppMenuItem {
                    objectName: "reset"
                    enabled: !draft.plain
                    iconName: "reset"
                    text: qsTr("Back to the original")
                    onTriggered: draft.reset()
                }
            }
        }
        MainButton {
            objectName: "save"
            Layout.leftMargin: 8
            text: qsTr("Save")
            tip: qsTr("Save (%1)").arg(saveKey.nativeText)
            enabled: root.ready && !root.saving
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
            id: stage
            anchors.centerIn: parent
            width: canvas.shown.width * canvas.scaling
            height: canvas.shown.height * canvas.scaling

            EditedPhoto {
                id: picture
                anchors.fill: parent
                editor: draft
                scaling: canvas.scaling
                whole: root.cropping
                uncoloured: comparing.on && !root.retouchShown
                visible: !(uncoloured && whole)
            }
            Image {
                objectName: "original"
                anchors.fill: parent
                visible: comparing.on && root.cropping
                source: draft.original
                asynchronous: true
            }
            Item {
                anchors.fill: parent
                clip: true

                MaskAreaLayer {
                    objectName: "maskArea"
                    // Its red would hide the colours to choose from.
                    visible: !root.tinting
                    x: -draft.crop.x * canvas.scaling
                    y: -draft.crop.y * canvas.scaling
                    width: draft.photo.width * canvas.scaling
                    height: draft.photo.height * canvas.scaling
                    transform: Matrix4x4 { matrix: picture.placing }
                    tool: maskTool
                    color: Theme.maskArea
                }
            }
            // The other shapes of the chosen mask, up to where the crop ends.
            Item {
                objectName: "otherShapes"
                anchors.fill: parent
                visible: root.ready && maskTool.active && maskTool.otherLines.length > 0 && !root.tinting && !root.choosing
                clip: true

                MarkLine {
                    x: -draft.crop.x * canvas.scaling
                    y: -draft.crop.y * canvas.scaling
                    faint: true
                    lines: maskTool.otherLines.map(line => line.map(point => Qt.point(point.x * canvas.scaling, point.y * canvas.scaling)))
                }
            }
            MaskFrame {
                objectName: "maskFrame"
                x: -draft.crop.x * canvas.scaling
                y: -draft.crop.y * canvas.scaling
                width: draft.frame.width * canvas.scaling
                height: draft.frame.height * canvas.scaling
                visible: root.ready && maskTool.active && maskTool.grips.length > 0 && !maskTool.painting && !root.tinting
                         && !root.choosing
                editor: draft
                tool: maskTool
                scaling: canvas.scaling
                margin: root.margin
            }
            PersonStage {
                id: personStage
                objectName: "personStage"
                anchors.fill: parent
                visible: root.ready && maskTool.active && root.choosing
                editor: draft
                tool: maskTool
                scaling: canvas.scaling
                placing: picture.placing
                pointed: root.pointedPerson
            }
            CropFrame {
                objectName: "cropFrame"
                anchors.fill: parent
                visible: root.ready && !comparing.on && root.cropping
                editor: draft
                scaling: canvas.scaling
            }
        }

        BrushLayer {
            objectName: "brushLayer"
            anchors.fill: parent
            visible: root.ready && maskTool.active && maskTool.painting && !root.tinting && !root.choosing
            tool: maskTool
            scaling: canvas.scaling
            corner: Qt.point(stage.x - draft.crop.x * canvas.scaling, stage.y - draft.crop.y * canvas.scaling)
        }

        SpotLayer {
            objectName: "spotLayer"
            anchors.fill: parent
            visible: root.ready && spotTool.active
            tool: spotTool
            corner: Qt.point(stage.x - draft.crop.x * canvas.scaling, stage.y - draft.crop.y * canvas.scaling)
            onRemovedLast: canvas.forceActiveFocus()
        }

        EyeLayer {
            objectName: "eyeLayer"
            anchors.fill: parent
            visible: root.ready && redEyeTool.active
            tool: redEyeTool
            corner: Qt.point(stage.x - draft.crop.x * canvas.scaling, stage.y - draft.crop.y * canvas.scaling)
            onRemovedLast: canvas.forceActiveFocus()
        }

        Magnifier {
            id: magnifier
            objectName: "magnifierLayer"
            anchors.fill: parent
            editor: draft
            scaling: canvas.scaling
            corner: Qt.point(stage.x - draft.crop.x * canvas.scaling, stage.y - draft.crop.y * canvas.scaling)
            active: root.ready && root.refining && root.part === PhotoEditorView.Part.Detail && !root.historyShown
            held: detailControls.held
            before: comparing.on
        }

        MouseArea {
            objectName: "pickedPhoto"
            x: stage.x
            y: stage.y
            width: stage.width
            height: stage.height
            visible: root.ready && (root.picking || root.tinting)
            cursorShape: Qt.CrossCursor
            onPressed: canvas.forceActiveFocus()
            onClicked: mouse => root.pick(Qt.point(draft.crop.x + mouse.x / canvas.scaling, draft.crop.y + mouse.y / canvas.scaling))
        }

        MouseArea {
            id: aimedPhoto

            // Where the drag began; undefined while nothing is held.
            property var from

            function letGo() {
                if (from !== undefined)
                    draft.settle()
                from = undefined
            }

            objectName: "aimedPhoto"
            x: stage.x
            y: stage.y
            width: stage.width
            height: stage.height
            visible: root.ready && root.aiming
            cursorShape: Qt.SizeVerCursor
            onPressed: mouse => {
                canvas.forceActiveFocus()
                const at = Qt.point(draft.crop.x + mouse.x / canvas.scaling, draft.crop.y + mouse.y / canvas.scaling)
                from = root.aim(at) ? mouse.y : undefined
            }
            onPositionChanged: mouse => {
                if (from !== undefined)
                    draft.moveAimed((from - mouse.y) / root.aimingStep)
            }
            onReleased: letGo()
            onCanceled: letGo()

            Connections {
                target: draft
                function onLeapt() { aimedPhoto.letGo() }
            }
        }

        AppBusyIndicator {
            anchors.centerIn: parent
            running: draft.status === PhotoEditor.Status.Loading
                     || (draft.status === PhotoEditor.Status.Ready && !picture.ready)
        }

        AppLabel {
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
            objectName: "originalNote"
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 20
            maximumWidth: canvas.width - 32
            text: magnifier.peeking ? qsTr("Before") : !comparing.on ? root.told : root.cropping ? qsTr("Original")
                  : root.retouchShown ? qsTr("Without the retouching") : qsTr("Without light and colour")
        }
    }

    AppLabel {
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
            Layout.alignment: Qt.AlignHCenter
            spacing: 2
            padding: 4
            background: Rectangle {
                radius: height / 2
                color: Theme.control
            }
            Accessible.name: qsTr("Parts of the editor")
            Keys.onLeftPressed: tabs.go(-1)
            Keys.onRightPressed: tabs.go(1)

            function go(by: int) {
                tabs.currentIndex = Math.max(0, Math.min(tabs.count - 1, tabs.currentIndex + by))
                tabs.currentItem.forceActiveFocus(Qt.TabFocusReason)
            }

            component Part: TabButton {
                id: tab

                required property string iconName

                // As many as fit into the panel.
                implicitWidth: 44
                implicitHeight: 36
                hoverEnabled: true
                Accessible.name: tab.text
                ToolTip.text: tab.text
                ToolTip.visible: tab.hovered
                ToolTip.delay: 700

                contentItem: Item {
                    Image {
                        anchors.centerIn: parent
                        source: Theme.icon(tab.iconName)
                        sourceSize: Qt.size(20, 20)
                        opacity: tab.checked ? 1 : Theme.secondaryText.a
                    }
                }
                background: Rectangle {
                    radius: height / 2
                    color: tab.checked ? Theme.controlPressed : tab.hovered ? Theme.control : "transparent"
                    border.width: tab.visualFocus ? 2 : 0
                    border.color: Theme.accent
                }
            }

            Part { iconName: "swatches"; text: qsTr("Looks") }
            Part { iconName: "crop"; text: qsTr("Crop") }
            Part { iconName: "sun"; text: qsTr("Light") }
            Part { iconName: "palette"; text: qsTr("Colour") }
            // The last ones, so that all others keep their places without them. A newer server
            // draws what an older one does.
            Repeater {
                model: root.detailed ? 1 : 0

                Part { iconName: "sparkles"; text: qsTr("Detail") }
            }
            Repeater {
                model: root.detailed && root.masking ? 1 : 0

                Part { iconName: "circle-dashed"; text: qsTr("Masks") }
            }
            Repeater {
                model: root.detailed && root.masking && root.retouching ? 1 : 0

                Part { iconName: "bandage"; text: qsTr("Retouch") }
            }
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
        AppLabel {
            objectName: "laterColour"
            Layout.fillWidth: true
            Layout.leftMargin: 20
            Layout.rightMargin: 20
            Layout.topMargin: 10
            visible: !draft.colourKnown && !root.cropping
            text: qsTr("A newer version of %1 changed more about light and colour than this one shows. All of it is kept.").arg(Application.displayName)
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 12
        }
        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.topMargin: 6
            currentIndex: root.part

            component Page: ControlsPage {
                padding: 20 - slack
            }

            Page {
                id: lookPage

                ColumnLayout {
                    x: lookPage.slack
                    y: x
                    width: lookPage.availableWidth - 2 * x
                    spacing: 16

                    ImprovementChips {
                        objectName: "improvementChips"
                        Layout.fillWidth: true
                        visible: improving.offersSky || improving.offersSubject
                        improvements: improving
                    }
                    LookControls {
                        objectName: "lookControls"
                        Layout.fillWidth: true
                        visible: improving.part === Improvements.Part.Photo
                        editor: draft
                        active: root.part === PhotoEditorView.Part.Looks && !root.historyShown && improving.part === Improvements.Part.Photo
                        onSaid: text => note.say(text)
                        onOpened: item => lookPage.show(item)
                    }
                    ImprovementControls {
                        objectName: "improvementControls"
                        Layout.fillWidth: true
                        visible: improving.part !== Improvements.Part.Photo
                        editor: draft
                        improvements: improving
                        tool: maskTool
                        onOpened: item => lookPage.show(item)
                        onTold: text => root.Accessible.announce(text)
                        onAdjusted: mask => {
                            root.part = PhotoEditorView.Part.Masks
                            maskTool.choose(mask, 0)
                        }
                    }
                    AppLabel {
                        objectName: "improvementHint"
                        Layout.fillWidth: true
                        visible: text !== ""
                        text: root.missesSubjects ? qsTr("The sky or people can be improved on their own, too. “Subject selection” has to be on for that, in the browser in the administration.")
                              : root.missesSky ? qsTr("The sky or people can be improved on their own, too. In the browser, the administration says what is still missing for that under “Subject selection”.") : ""
                        wrapMode: Text.Wrap
                        color: Theme.secondaryText
                        font.pixelSize: 12
                    }
                }
            }
            Page {
                id: cropPage

                CropControls {
                    id: cropControls
                    objectName: "cropControls"
                    x: cropPage.slack
                    y: x
                    width: cropPage.availableWidth - 2 * x
                    editor: draft
                    tilting: root.tilting
                    onSaid: text => note.say(text)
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
                    id: colourControls
                    objectName: "colourControls"
                    x: colourPage.slack
                    y: x
                    width: colourPage.availableWidth - 2 * x
                    editor: draft
                    picking: root.picking
                    onPickingToggled: root.picking = !root.picking
                    aiming: root.aiming
                    onAimingToggled: root.aiming = !root.aiming
                }
            }
            Page {
                id: detailPage

                DetailControls {
                    id: detailControls
                    objectName: "detailControls"
                    x: detailPage.slack
                    y: x
                    width: detailPage.availableWidth - 2 * x
                    editor: draft
                    grained: root.grained
                    refining: root.refining
                    onRefined: magnifier.wake()
                }
            }
            Page {
                id: maskPage

                ColumnLayout {
                    x: maskPage.slack
                    y: x
                    width: maskPage.availableWidth - 2 * x

                    MaskControls {
                        objectName: "maskControls"
                        Layout.fillWidth: true
                        visible: !root.choosing
                        editor: draft
                        tool: maskTool
                        brushKey: paintKey.nativeText
                        removeKey: deleteKey.nativeText
                        colours: root.maskColours
                        joins: root.maskShapes
                        finds: root.subjects || maskTool.knowsSubject
                        findsSky: root.sky || maskTool.knowsSky
                        findsPersons: root.persons
                        missesSubject: root.missesSubjects
                        missesSky: root.missesSky
                        missesPersons: root.missesPersons
                        tinting: root.tinting
                        onTintingToggled: root.tinting = !root.tinting
                        onTold: text => root.Accessible.announce(text)
                        onRemoved: root.removeMask()
                        onShapeRemoved: root.removeShape()
                    }
                    PersonChoice {
                        id: personChoice
                        objectName: "personChoice"
                        Layout.fillWidth: true
                        visible: root.choosing
                        editor: draft
                        tool: maskTool
                        pointed: root.pointedPerson
                    }
                }
            }
            Page {
                id: spotPage

                SpotControls {
                    objectName: "spotControls"
                    x: spotPage.slack
                    y: x
                    width: spotPage.availableWidth - 2 * x
                    editor: draft
                    tool: spotTool
                    eyeTool: redEyeTool
                    eyeing: root.eyeing
                    eyes: root.eyes
                    removeKey: deleteKey.nativeText
                    onEyeingToggled: root.eyeing = !root.eyeing
                    onRemoved: root.removeRetouching()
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
        past: EditHistory {
            objectName: "history"
            editor: draft
            active: root.historyShown
            versions: kept
            onRefused: problem => note.say(Library.describeLive(problem))
        }
        onClosed: root.historyShown = false
        onKeepRequested: row => {
            keepVersionDialog.row = row
            keepVersionDialog.name = history.past.suggestedName(row)
            keepVersionDialog.open()
        }
        onDropRequested: name => {
            const undo = kept.drop(name)
            if (undo !== undefined)
                root.versionDropped(qsTr("“%1” is no longer a version. It stays in the history.").arg(name), undo)
        }
    }

    VersionDialog {
        id: keepVersionDialog
        objectName: "keepVersionDialog"
        // Of the history.
        property int row: -1
        versions: kept
        title: qsTr("Keep as version")
        acceptText: qsTr("Keep")
        onChosen: name => {
            if (history.past.keep(keepVersionDialog.row, name))
                note.say(qsTr("Kept as “%1”.").arg(name))
        }
    }

    VersionDialog {
        id: saveVersionDialog
        objectName: "saveVersionDialog"

        // What it is kept as already; empty for nothing.
        property string own
        // Whether what the photo has shown so far gets a name, too.
        property bool keepsEarlier: false
        readonly property string earlier: keepsEarlier && entered !== "" ? kept.earlierBeside(entered) : ""

        versions: kept
        title: qsTr("Save as new version")
        acceptText: qsTr("Save")
        outcome: !visible ? "" : [entered === own ? "" : kept.moved(entered),
                                  earlier !== "" ? qsTr("What the photo has shown so far is kept as “%1”.").arg(earlier) : ""]
                                 .filter(part => part !== "").join(" ")
        onAccepted: root.forceActiveFocus()
        // The view goes away by it.
        onChosen: name => Qt.callLater(root.saveVersion, name, saveVersionDialog.earlier)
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
