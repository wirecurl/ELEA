pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// The collections that hold something: those of what the user did, then by what photos show, then by their kind.
LibraryPage {
    id: root

    property string backTitle
    // Why the library could not ask the server.
    property int problem: Library.problem
    property bool refreshing: Library.refreshing

    readonly property int known: Library.collectionsState
    readonly property list<var> groups: [
        { title: qsTr("For you"), group: Library.CollectionGroup.ForYou },
        { title: qsTr("Content"), group: Library.CollectionGroup.Content, notes: recognition.notes },
        { title: qsTr("Media types"), group: Library.CollectionGroup.MediaTypes }
    ].map(({ title, group, notes = [] }) => ({
        title, notes, collections: Library.collections.filter(collection => collection.group === group),
        mayGrow: group === Library.CollectionGroup.Content && recognition.unfinished
    })).filter(group => group.collections.length > 0 || group.mayGrow)
    readonly property int columns: Math.max(2, Math.floor(content.width / 200))
    // The collection the keys are at, by its id: every change of the library makes the cards anew.
    property string cursor
    readonly property string focused: Library.collections.some(collection => collection.id === root.cursor)
                                      ? root.cursor : root.groups.find(group => group.collections.length > 0)?.collections[0].id ?? ""

    signal back()

    // The collection next to the one the keys are at: by `across` cards, over the end of a row, or by `down` rows, where
    // a shorter one is entered at its end. That one itself where there is none.
    function beside(across: int, down: int): string {
        const rows = []
        for (const group of root.groups) {
            for (let first = 0; first < group.collections.length; first += root.columns)
                rows.push(group.collections.slice(first, first + root.columns))
        }
        if (across !== 0) {
            const all = [].concat(...rows)
            return all[all.findIndex(collection => collection.id === root.focused) + across]?.id ?? root.focused
        }
        const at = rows.findIndex(row => row.some(collection => collection.id === root.focused))
        const row = rows[at + down]
        if (row === undefined)
            return root.focused
        const column = rows[at].findIndex(collection => collection.id === root.focused)
        return row[Math.min(column, row.length - 1)].id
    }

    title: qsTr("Collections")

    Recognition {
        id: recognition
        library: Library
        active: root.current
    }

    component Collection: Card {
        id: card

        required property var modelData

        width: Math.floor(content.width / root.columns)
        focus: card.modelData.id === root.focused
        source: card.modelData.cover
        caption: card.modelData.name
        detail: qsTr("%Ln item(s)", "", card.modelData.count)
        onActiveFocusChanged: {
            if (!card.activeFocus)
                return
            root.cursor = card.modelData.id
            // A click must find the card where it was.
            if (card.focusReason === Qt.MouseFocusReason)
                return
            // With the title of the group.
            const top = card.mapToItem(content, 0, 0).y - 40
            const bottom = top + 40 + card.height
            const inView = Math.max(results.contentY, bottom - results.height + results.bottomMargin)
            results.contentY = Math.max(-results.topMargin, Math.min(inView, top - results.topMargin))
        }
        onClicked: root.opened(Assets.Collection, card.modelData.id, card.modelData.name)
    }

    Flickable {
        id: results
        objectName: "collections"
        anchors.fill: parent
        topMargin: Theme.headerHeight + 8
        bottomMargin: 130
        contentWidth: width
        contentHeight: content.height
        boundsBehavior: Flickable.StopAtBounds
        focus: true
        ScrollBar.vertical: PageScrollBar {}

        Keys.onLeftPressed: root.cursor = root.beside(-1, 0)
        Keys.onRightPressed: root.cursor = root.beside(1, 0)
        Keys.onUpPressed: root.cursor = root.beside(0, -1)
        Keys.onDownPressed: root.cursor = root.beside(0, 1)

        SmoothScroll { flickable: results }

        Column {
            id: content
            x: Theme.margin - 8
            width: results.width - 2 * x
            spacing: 24

            Repeater {
                model: root.groups

                CardSection {
                    required property var modelData
                    width: content.width
                    title: modelData.title
                    notes: modelData.notes
                    model: modelData.collections
                    delegate: Collection {}
                }
            }
        }
    }

    Column {
        readonly property bool failed: root.known === Library.Collections.Incomplete && !root.refreshing
                                       && root.problem !== Library.Problem.None

        anchors.centerIn: parent
        visible: root.groups.length === 0 && root.known !== Library.Collections.Unread
        width: Math.min(420, parent.width - 2 * Theme.margin)
        spacing: 10

        AppBusyIndicator {
            anchors.horizontalCenter: parent.horizontalCenter
            running: root.known === Library.Collections.Incomplete && !parent.failed
            visible: running
        }
        Label {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            text: root.known === Library.Collections.Incomplete ? qsTr("Putting the collections together")
                  : root.known === Library.Collections.Untold ? qsTr("The server is too old for collections")
                  : qsTr("No collections yet")
            color: Theme.text
            font.pixelSize: 20
            font.weight: Font.Bold
        }
        Label {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            text: parent.failed ? qsTr("What belongs to them comes from your server.") + " " + Library.describe(root.problem)
                  : root.known === Library.Collections.Incomplete ? qsTr("This computer is still fetching what belongs to them. The photos are there meanwhile.")
                  : root.known === Library.Collections.Untold ? qsTr("They appear here by themselves once it has been updated.")
                  : qsTr("Photos and videos gather here by themselves: what you added or edited last, and by kind, such as selfies, panoramas and screenshots.")
            color: Theme.secondaryText
            font.pixelSize: 14
        }
        IconButton {
            anchors.horizontalCenter: parent.horizontalCenter
            height: 36
            visible: parent.failed
            text: qsTr("Try Again")
            fill: Theme.control
            onClicked: Library.refresh()
        }
    }

    Item {
        width: parent.width
        height: Theme.headerHeight

        HeaderGlass {
            anchors.fill: parent
            content: results
            ground: root.ground
        }

        IconButton {
            id: backButton
            x: 16
            anchors.verticalCenter: parent.verticalCenter
            height: 44
            iconName: "back"
            text: root.backTitle
            onClicked: root.back()
        }

        PageTitle {
            x: backButton.x + backButton.width + 12
            anchors.verticalCenter: parent.verticalCenter
            title: root.title
            room: filterButton.x - 16 - x
        }

        LibraryFilterButton {
            id: filterButton
            anchors.right: parent.right
            anchors.rightMargin: Theme.margin + root.accountSpace
            anchors.verticalCenter: parent.verticalCenter
            following: true
        }
    }

    Shortcut { sequences: [StandardKey.Cancel]; enabled: root.current; onActivated: root.back() }
}
