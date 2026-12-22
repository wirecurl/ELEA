pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Elea

// The people Immich recognised; those without a name only on request.
CollectionPage {
    id: root

    property bool showUnnamed: false
    readonly property var named: Library.people.filter(person => person.name !== "")
    readonly property int unnamedCount: Library.people.length - named.length

    title: qsTr("People")
    subtitle: qsTr("%Ln person(s)", "", named.length)
    minimumCardWidth: 150
    model: showUnnamed ? Library.people : named
    emptyText: Library.backend === Library.Backend.Elea ? qsTr("%1 does not recognise people yet.").arg(Application.displayName)
                                                        : qsTr("Name people in Immich to find them here.")

    delegate: Card {
        id: person
        required property var modelData
        width: GridView.view.cellWidth
        round: true
        source: "image://asset/face/" + person.modelData.id
        caption: person.modelData.name !== "" ? person.modelData.name : qsTr("Unnamed")
        onClicked: root.opened(Assets.Person, person.modelData.id, caption)
    }

    footer: Item {
        width: GridView.view.width
        height: root.unnamedCount > 0 ? 72 : 0
        visible: root.unnamedCount > 0

        Button {
            anchors.centerIn: parent
            text: root.showUnnamed ? qsTr("Hide unnamed people") : qsTr("Show %Ln unnamed people", "", root.unnamedCount)
            flat: true
            onClicked: root.showUnnamed = !root.showUnnamed
        }
    }
}
