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
    readonly property int askedFor: root.onElea ? root.hidden.length : root.unnamed.length

    title: qsTr("People")
    subtitle: qsTr("%Ln person(s)", "", root.named.length)
    minimumCardWidth: 150
    model: root.named.concat(root.onElea || root.showUnnamed ? root.unnamed : [], root.showHidden ? root.hidden : [])
    emptyText: root.onElea ? qsTr("Here you find the people the server recognises in your photos.")
                           : qsTr("Name people in Immich to find them here.")

    tools: LibraryFilterButton { visible: Library.hasSharedLibrary }

    delegate: Card {
        id: person
        required property var modelData
        width: GridView.view.cellWidth
        round: true
        source: person.modelData.cover !== "" ? "image://asset/face/" + person.modelData.cover : ""
        caption: person.modelData.name !== "" ? person.modelData.name : qsTr("Unnamed")
        detail: root.onElea ? qsTr("%Ln photo(s)", "", person.modelData.count) : ""
        opacity: person.modelData.hidden ? 0.5 : 1
        onClicked: root.opened(Assets.Person, person.modelData.id, caption)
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
