pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// The people of the library: those with a name first and, of an Elea library, the others after them and the hidden ones
// on request. Of an Immich library the others are on request too.
CollectionPage {
    id: root

    property bool onElea: Library.backend === Library.Backend.Elea
    property var people: Library.people
    property bool showUnnamed: false
    property bool showHidden: false
    readonly property var named: root.people.filter(person => person.name !== "" && !person.hidden)
    readonly property var unnamed: root.people.filter(person => person.name === "" && !person.hidden)
    readonly property var hidden: root.people.filter(person => person.hidden)
    // Known once the server said so; until then the page says nothing about it.
    readonly property bool asked: root.onElea && personActions.people.status === People.Status.Ready
    property int suggestionCount: root.asked ? personActions.people.suggestionCount : 0
    readonly property int askedFor: root.onElea ? root.hidden.length : root.unnamed.length

    title: qsTr("People")
    subtitle: qsTr("%Ln person(s)", "", root.named.length)
    minimumCardWidth: 150
    model: root.named.concat(root.onElea || root.showUnnamed ? root.unnamed : [], root.showHidden ? root.hidden : [])
    emptyText: {
        if (!root.onElea)
            return qsTr("Name people in Immich to find them here.")
        if (root.people.length > 0)
            return qsTr("Everybody here is hidden.")
        if (!root.asked || personActions.people.searching)
            return qsTr("Here you find the people the server recognises in your photos, once a few show them.")
        return personActions.people.admin
                ? qsTr("The server doesn’t look for the people in the photos. You can have it do so in the web app, under Administration.")
                : qsTr("The server doesn’t look for the people in the photos. An administrator can have it do so.")
    }

    // What the server is not sure about waits for an answer.
    signal reviewRequested()

    tools: [
        IconButton {
            height: 36
            anchors.verticalCenter: parent?.verticalCenter
            visible: root.suggestionCount > 0
            iconName: "sparkle"
            text: qsTr("%Ln suggestion(s)", "", root.suggestionCount)
            fill: Theme.accent
            hoverFill: Qt.lighter(Theme.accent, 1.15)
            onClicked: root.reviewRequested()
        },
        LibraryFilterButton { visible: Library.hasSharedLibrary }
    ]

    PersonActions {
        id: personActions
        people.question: root.onElea && root.current ? People.Question.Search : People.Question.Nothing
        onTold: (text, undo) => root.told(text, undo)
    }

    PersonMenu {
        id: menu
        actions: personActions
    }

    delegate: Card {
        id: person
        required property var modelData
        width: GridView.view.cellWidth
        round: true
        source: person.modelData.cover !== "" ? "image://asset/face/" + person.modelData.cover : ""
        caption: person.modelData.name !== "" ? person.modelData.name : qsTr("Unnamed")
        // Somebody may be in either library, on their own.
        readonly property bool marked: person.modelData.shared && Library.libraryFilter === Library.LibraryFilter.All
        detail: !root.onElea ? ""
                : person.marked ? qsTr("%Ln photo(s), shared", "", person.modelData.count)
                                : qsTr("%Ln photo(s)", "", person.modelData.count)
        opacity: person.modelData.hidden ? 0.5 : 1
        onClicked: root.opened(Assets.Person, person.modelData.id, caption)
        onMenuRequested: position => {
            if (!root.onElea)
                return
            menu.person = person.modelData
            menu.popup(person, position)
        }
    }

    footer: Item {
        width: GridView.view.width
        height: root.askedFor > 0 ? 72 : 0
        visible: root.askedFor > 0

        Button {
            anchors.centerIn: parent
            text: root.onElea ? (root.showHidden ? qsTr("Leave out hidden people")
                                                 : qsTr("Show %Ln hidden people", "", root.hidden.length))
                              : root.showUnnamed ? qsTr("Hide unnamed people")
                                                 : qsTr("Show %Ln unnamed people", "", root.unnamed.length)
            flat: true
            onClicked: {
                if (root.onElea)
                    root.showHidden = !root.showHidden
                else
                    root.showUnnamed = !root.showUnnamed
            }
        }
    }
}
