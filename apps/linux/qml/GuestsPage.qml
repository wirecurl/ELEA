pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// What guests sent through links to the user's albums, for the user to take in or decline: by who sent it, and the latest
// first.
LibraryPage {
    id: root

    required property GuestDesk desk
    // Shown on the back button; empty for the first page of a section.
    property string backTitle
    // The blurred scene behind the frosted bar, and what it was captured from.
    required property Item blurSource
    required property Item backdrop
    readonly property bool refused: files.filter === GuestFiles.Filter.Refused
    // Why the server has to be waited for; None while it answers.
    property int trouble: Library.problem !== Library.Problem.None ? Library.problem : files.problem
    // What the server has not confirmed may have been decided about long since.
    readonly property bool canDecide: root.trouble === Library.Problem.None && files.current && !root.desk.busy
    // What a decision is about: the file in the viewer, or else those picked. Untyped: QML has no list of 64-bit keys.
    readonly property var chosen: viewer.active ? (viewer.key !== "" ? [Number(viewer.key)] : [])
                                                : picked.count > 0 ? picked.keys() : []
    // The count, here and below, is what tells of any change of the files.
    readonly property var viewed: files.count > 0 && viewer.active && viewer.key !== ""
                                  ? files.fileOf(Number(viewer.key)) : ({})
    readonly property bool canAccept: files.count > 0 && !root.refused && root.canDecide
                                      && files.acceptable(root.chosen).length > 0
    // Whether some were picked since picking began.
    property bool hadPicked: false

    signal back

    function stepBack(): bool {
        if (viewer.active) {
            viewer.close()
            return true
        }
        if (picked.active) {
            picked.active = false
            return true
        }
        return false
    }

    function show(filter: int) {
        picked.active = false
        files.filter = filter
        files.load()
        timelineView.scrollToFraction(0)
    }

    function decide(decision: int, keys = root.chosen) {
        if (!root.canDecide || keys.length === 0)
            return
        if (decision === GuestDesk.Decision.Delete) {
            deleteDialog.keys = keys
            deleteDialog.open()
        } else {
            root.desk.decide(decision, files, keys)
        }
    }

    // Declines what waits, and deletes what was declined.
    function remove(keys = root.chosen) {
        root.decide(root.refused ? GuestDesk.Decision.Delete : GuestDesk.Decision.Refuse, keys)
    }

    title: qsTr("From guests")
    timeline: timelineView
    viewing: viewer.active
    picking: picked.active
    ground: Theme.ground(timelineView.ambientColor)
    onCurrentChanged: if (root.current) files.load()

    Connections {
        target: Library
        enabled: root.current
        // Whatever changes on the server comes with a refresh.
        function onRefreshingChanged() {
            if (!Library.refreshing)
                files.load()
        }
    }

    GuestFiles {
        id: files
        library: Library
    }

    Assets {
        id: guestAssets
        library: Library
        scope: Assets.Guests
        scopeId: files.scopeId
        // Once the picked ones that left are dropped, there may be nothing to decide about any more.
        onReset: Qt.callLater(() => {
            if (root.hadPicked && picked.count === 0)
                picked.active = false
        })
    }

    Selection {
        id: picked
        assets: guestAssets
        onChanged: if (picked.count > 0) root.hadPicked = true
        onActiveChanged: if (!picked.active) root.hadPicked = false
    }

    ConfirmDialog {
        id: deleteDialog
        objectName: "deleteDialog"
        // Untyped for the same reason as chosen.
        property var keys: []
        title: qsTr("Delete %Ln item(s) permanently?", "", keys.length)
        text: qsTr("This can’t be undone. The files the guest sent are removed from the server.")
        acceptText: qsTr("Delete permanently")
        destructive: true
        onAccepted: root.desk.decide(GuestDesk.Decision.Delete, files, keys)
    }

    Rectangle {
        anchors.fill: parent
        color: root.ground
    }

    SpokenTimeline {
        id: timelineView
        objectName: "timeline"
        anchors.fill: parent
        title: root.title
        describe: index => files.count > 0 ? [files.fileOf(guestAssets.assetKey(index)).called ?? "",
                                              guestAssets.longDateText(index), guestAssets.timeText(index)] : []
        assets: guestAssets
        spacing: 2
        zoomLevel: 3
        sections: Timeline.Day
        headerHeight: 124
        leftInset: Theme.margin
        rightInset: Theme.margin
        topInset: Theme.headerHeight + intro.height
        bottomInset: 220
        selectionColor: Theme.text
        selection: picked
        checkColor: Theme.accent
        focus: true
        activeFocusOnTab: true
        enabled: !viewer.active
        layer.enabled: true
        layer.smooth: true
        onActivated: index => viewer.show(index)
        onMenuRequested: (index, position) => fileMenu.show(index, position)
    }

    Viewer {
        id: viewer
        objectName: "viewer"
        anchors.fill: parent
        timeline: timelineView
        foreign: true
        pictured: root.viewed.state === GuestFiles.State.Ready
    }

    FoundNotes {
        anchors.fill: parent
        visible: !viewer.active
        timeline: timelineView
        source: files
        color: Theme.text
    }

    // Which files are shown, once some were declined, and what becomes of them. It scrolls with them.
    Column {
        id: intro
        objectName: "intro"
        x: Theme.margin
        y: guestAssets.count > 0 ? timelineView.tilesTop - timelineView.headerHeight - intro.height : Theme.headerHeight
        width: parent.width - 2 * Theme.margin
        height: implicitHeight
        visible: !viewer.active
        spacing: 12
        topPadding: 4

        Row {
            spacing: 8
            visible: root.desk.refused > 0 || root.refused

            Choice {
                objectName: "waitingChoice"
                text: qsTr("Waiting")
                chosen: !root.refused
                onClicked: root.show(GuestFiles.Filter.Waiting)
            }
            Choice {
                objectName: "refusedChoice"
                text: qsTr("Declined")
                chosen: root.refused
                onClicked: root.show(GuestFiles.Filter.Refused)
            }
        }
        AppLabel {
            objectName: "guestsNote"
            width: parent.width
            visible: guestAssets.count > 0
            wrapMode: Text.Wrap
            text: root.refused ? qsTr("What you declined can be put back until its days are over.")
                               : qsTr("Only you see these. What stays undecided is deleted on the day given.")
            color: Theme.secondaryText
            font.pixelSize: 14
        }
    }

    Repeater {
        // By number, as every frame of a scroll brings new headers and would make all of these anew.
        model: timelineView.headers.length

        GuestHeading {
            id: heading
            objectName: "guestHeading"
            required property int index
            readonly property var place: timelineView.headers[heading.index]
            readonly property int first: heading.place?.index ?? -1
            x: Theme.margin
            y: heading.place?.y ?? 0
            width: root.width - 2 * Theme.margin
            height: timelineView.headerHeight
            visible: !viewer.active
            batch: files.count > 0 && guestAssets.count > 0 ? files.batchOf(guestAssets.assetKey(heading.first)) : ({})
            onAllPicked: picked.toggleAll(heading.batch.first, heading.batch.count)
        }
    }

    Column {
        id: absence
        objectName: "absence"
        // Without the server nothing is known, which is something else than nothing being there.
        readonly property bool failed: !files.loading && root.trouble !== Library.Problem.None
        readonly property bool settled: files.known && files.current

        anchors.centerIn: parent
        width: Math.min(420, parent.width - 2 * Theme.margin)
        spacing: 10
        visible: guestAssets.count === 0 && !viewer.active

        AppBusyIndicator {
            anchors.horizontalCenter: parent.horizontalCenter
            running: absence.visible && !absence.failed && !absence.settled
            visible: running
        }
        AppLabel {
            objectName: "absenceTitle"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            visible: text !== ""
            text: absence.failed ? qsTr("Not loaded yet")
                  : !absence.settled ? ""
                  : root.refused ? qsTr("Nothing declined") : qsTr("Nothing waits for you")
            color: Theme.text
            font.pixelSize: 20
            font.weight: Font.Bold
        }
        AppLabel {
            objectName: "absenceText"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            visible: text !== ""
            text: absence.failed ? Library.describeLive(root.trouble)
                  : !absence.settled ? ""
                  : root.refused ? qsTr("What you decline stays here for a few days, so you can put it back.")
                  : !root.desk.enabled ? qsTr("Guests can’t add photos on this server. An administrator can allow it.")
                  : qsTr("What guests add through a link to one of your albums shows up here, and only you see it.")
            color: Theme.secondaryText
            font.pixelSize: 14
        }
        IconButton {
            objectName: "againButton"
            anchors.horizontalCenter: parent.horizontalCenter
            height: 36
            visible: absence.failed
            text: qsTr("Try Again")
            fill: Theme.control
            // The files follow it.
            onClicked: Library.refresh()
        }
    }

    HeaderGlass {
        width: parent.width
        height: Theme.headerHeight
        content: timelineView
        ground: root.ground
        opacity: viewer.active ? 0 : 1
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.fast } }
    }

    Item {
        id: header
        width: parent.width
        height: Theme.headerHeight

        IconButton {
            id: backButton
            objectName: "backButton"
            x: 16
            anchors.verticalCenter: parent.verticalCenter
            height: 44
            visible: root.backTitle !== "" && !viewer.active
            iconName: "back"
            text: root.backTitle
            onClicked: root.back()
        }
        PageTitle {
            objectName: "pageTitle"
            x: backButton.visible ? backButton.x + backButton.width + 12 : Theme.margin
            anchors.verticalCenter: parent.verticalCenter
            visible: !viewer.active
            title: root.title
            detail: picked.active ? picked.count > 0 ? qsTr("%L1 selected").arg(picked.count) : qsTr("Select items")
                    : Library.problem === Library.Problem.Offline ? qsTr("Offline")
                    : guestAssets.count > 0 ? qsTr("%Ln item(s)", "", guestAssets.count) : ""
            detailColor: Library.problem !== Library.Problem.None && !picked.active ? Theme.danger : Theme.secondaryText
            room: selectRow.x - 16 - x
        }
        Row {
            id: selectRow
            anchors.right: parent.right
            anchors.rightMargin: Theme.margin + root.accountSpace
            anchors.verticalCenter: parent.verticalCenter
            visible: !viewer.active && guestAssets.count > 0

            IconButton {
                objectName: "selectButton"
                height: 36
                visible: !picked.active
                iconName: "select"
                tip: qsTr("Select")
                onClicked: picked.active = true
            }
            MainButton {
                objectName: "doneButton"
                height: 36
                visible: picked.active
                text: qsTr("Done")
                onClicked: picked.active = false
            }
        }
    }

    // Who sent the file that fills the window, and where it goes.
    Item {
        objectName: "viewedFrom"
        width: parent.width
        height: 140
        opacity: viewer.active ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: Theme.fast } }

        // Keeps it readable on bright photos.
        Rectangle {
            anchors.fill: parent
            gradient: Gradient {
                GradientStop { position: 0; color: Qt.rgba(0, 0, 0, 0.5) }
                GradientStop { position: 1; color: "transparent" }
            }
        }
        IconButton {
            id: viewerBack
            objectName: "viewerBack"
            x: 16
            y: (Theme.headerHeight - height) / 2
            height: 44
            iconName: "back"
            tip: root.title
            onClicked: viewer.close()
        }
        Column {
            id: sender
            readonly property var batch: files.count > 0 && viewer.active && viewer.key !== ""
                                         ? files.batchOf(Number(viewer.key)) : ({})
            anchors.left: viewerBack.right
            anchors.leftMargin: 10
            anchors.right: parent.right
            anchors.rightMargin: 16
            y: (Theme.headerHeight - height) / 2

            AppLabel {
                objectName: "viewedGuest"
                width: parent.width
                elide: Text.ElideRight
                text: sender.batch.name ?? ""
                color: Theme.text
                font.pixelSize: 15
                font.weight: Font.Bold
            }
            AppLabel {
                objectName: "viewedAlbum"
                width: parent.width
                elide: Text.ElideRight
                text: [sender.batch.about, sender.batch.times].filter(part => part).join("  ·  ")
                color: Qt.rgba(1, 1, 1, 0.7)
                font.pixelSize: 12
            }
        }
    }

    // In place of the picture there is not yet, or never will be.
    AppLabel {
        objectName: "missingNote"
        anchors.centerIn: parent
        width: Math.min(parent.width - 80, 420)
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        visible: text !== ""
        text: root.viewed.state === undefined || root.viewed.state === GuestFiles.State.Ready ? ""
              : files.obstacleOf([Number(viewer.key)])
        color: Theme.text
        font.pixelSize: 15
        font.weight: Font.Medium
    }

    // What there is to know before deciding.
    PictureNote {
        objectName: "decisionNote"
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: decisions.top
        anchors.bottomMargin: 12
        maximumWidth: parent.width - 160
        text: {
            if (!decisions.wanted)
                return ""
            if (root.trouble !== Library.Problem.None)
                return Library.describeLive(root.trouble)
            if (!viewer.active)
                return root.refused || files.count === 0 ? "" : files.obstacleOf(root.chosen)
            const about = [root.viewed.note]
            if (root.viewed.video === true && root.viewed.state === GuestFiles.State.Ready) {
                about.push(root.viewed.length,
                           root.refused ? "" : qsTr("You can play the video once you accept it, or now in the browser."))
            }
            return root.viewed.state === GuestFiles.State.Ready ? about.filter(part => part).join("  ·  ") : ""
        }
    }

    // Where the dock is otherwise.
    Frost {
        id: decisions
        objectName: "decisions"
        readonly property bool wanted: picked.active || viewer.active
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Theme.dockMargin
        width: decisionRow.implicitWidth + 16
        height: Theme.dockHeight
        source: root.blurSource
        backdrop: root.backdrop
        tint: Qt.rgba(root.ground.r, root.ground.g, root.ground.b, 0.62)
        opacity: wanted ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: 220 } }

        component Action: IconButton {
            height: 44
            enabled: root.canDecide && root.chosen.length > 0
        }

        Row {
            id: decisionRow
            anchors.centerIn: parent
            spacing: 4

            Action {
                objectName: "acceptAction"
                visible: !root.refused
                enabled: root.canAccept
                iconName: "check"
                tip: qsTr("Accept (%1)").arg(acceptKey.nativeText)
                onClicked: root.decide(GuestDesk.Decision.Accept)
            }
            Action {
                objectName: "refuseAction"
                visible: !root.refused
                iconName: "ban"
                tip: qsTr("Decline (%1)").arg(removeKey.nativeText)
                onClicked: root.remove()
            }
            Action {
                objectName: "restoreAction"
                visible: root.refused
                iconName: "undo"
                tip: qsTr("Put back")
                onClicked: root.decide(GuestDesk.Decision.Restore)
            }
            Action {
                id: moreAction
                objectName: "moreAction"
                visible: root.refused
                iconName: "more"
                tip: qsTr("More")
                ToolTip.visible: hovered && !moreMenu.visible
                onClicked: moreMenu.open()

                AppMenu {
                    id: moreMenu
                    x: moreAction.width - width
                    y: -height - 12
                    width: 260
                    transformOrigin: Item.BottomRight

                    AppMenuItem {
                        objectName: "deleteItem"
                        iconName: "trash"
                        text: qsTr("Delete permanently…")
                        hint: removeKey.nativeText
                        onTriggered: root.remove()
                    }
                }
            }
        }
    }

    // What a right click or the menu key offers for a file, or for every picked one if it is one of them.
    AppMenu {
        id: fileMenu
        objectName: "fileMenu"
        width: 260
        property int index: -1
        // Untyped for the same reason as chosen.
        property var keys: []

        function show(index: int, position: point) {
            const key = guestAssets.assetKey(index)
            fileMenu.index = index
            fileMenu.keys = picked.contains(key) ? picked.keys() : [key]
            fileMenu.popup(timelineView, position)
        }

        component Decision: AppMenuItem {
            enabled: root.canDecide
        }

        AppMenuItem {
            visible: fileMenu.keys.length === 1
            iconName: "photos"
            text: qsTr("Open")
            onTriggered: viewer.show(fileMenu.index)
        }
        Decision {
            objectName: "acceptItem"
            visible: !root.refused
            enabled: root.canDecide && files.count > 0 && files.acceptable(fileMenu.keys).length > 0
            iconName: "check"
            text: qsTr("Accept")
            hint: acceptKey.nativeText
            onTriggered: root.decide(GuestDesk.Decision.Accept, fileMenu.keys)
        }
        Decision {
            visible: !root.refused
            iconName: "ban"
            text: qsTr("Decline")
            hint: removeKey.nativeText
            onTriggered: root.remove(fileMenu.keys)
        }
        Decision {
            visible: root.refused
            iconName: "undo"
            text: qsTr("Put back")
            onTriggered: root.decide(GuestDesk.Decision.Restore, fileMenu.keys)
        }
        Decision {
            visible: root.refused
            iconName: "trash"
            text: qsTr("Delete permanently…")
            hint: removeKey.nativeText
            onTriggered: root.remove(fileMenu.keys)
        }
    }

    Shortcut { sequences: [StandardKey.Cancel]; enabled: root.current && (viewer.active || picked.active || root.backTitle !== ""); onActivated: if (!root.stepBack()) root.back() }
    Shortcut { sequences: [StandardKey.SelectAll]; enabled: root.current && !viewer.active && guestAssets.count > 0; onActivated: picked.selectAll() }
    Shortcut { sequences: [StandardKey.Deselect]; enabled: root.current && !viewer.active && picked.count > 0; onActivated: picked.clear() }
    Shortcut { id: acceptKey; sequence: "A"; autoRepeat: false; enabled: root.current && root.canAccept; onActivated: root.decide(GuestDesk.Decision.Accept) }
    Shortcut { id: removeKey; sequences: [StandardKey.Delete, "Backspace"]; autoRepeat: false; enabled: root.current && root.canDecide && root.chosen.length > 0; onActivated: root.remove() }
    Shortcut { sequence: "Left"; enabled: root.current && viewer.active; onActivated: viewer.step(-1) }
    Shortcut { sequence: "Right"; enabled: root.current && viewer.active; onActivated: viewer.step(1) }
    Shortcut { sequence: "Z"; autoRepeat: false; enabled: root.current && viewer.active; onActivated: viewer.toggleZoom() }
    Shortcut { sequences: ["Return", "Enter"]; enabled: root.current && !viewer.active && timelineView.selectedIndex >= 0; onActivated: viewer.show(timelineView.selectedIndex) }
    // While picking, the space bar picks the file under the keyboard cursor instead of opening it.
    Shortcut {
        sequence: "Space"
        enabled: root.current && (viewer.active || timelineView.selectedIndex >= 0)
        onActivated: {
            if (viewer.active)
                viewer.close()
            else if (picked.active)
                picked.toggle(timelineView.selectedIndex)
            else
                viewer.show(timelineView.selectedIndex)
        }
    }
    Shortcut {
        sequences: ["Menu", "Shift+F10"]
        enabled: root.current && !viewer.active && timelineView.selectedIndex >= 0
        onActivated: {
            const tile = timelineView.tileRect(timelineView.selectedIndex)
            fileMenu.show(timelineView.selectedIndex, Qt.point(tile.x + tile.width / 2, tile.y + tile.height / 2))
        }
    }
}
