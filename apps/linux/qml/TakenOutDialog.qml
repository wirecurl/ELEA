import QtQuick
import Elea

// Asks what becomes of the photos taken out of a comparison: They stay where they are, or go to the trash.
ConfirmDialog {
    id: root

    // Those that can go to the trash. Untyped: QML has no type for the 64-bit keys, and list<real> drops them.
    property var keys: []
    // How many more only an album shows.
    property int foreign: 0
    // Whether some of them are in the shared library.
    property bool shared: false

    // Nothing is left to ask about.
    onKeysChanged: if (root.visible && root.keys.length === 0) root.otherwise()

    // For the three buttons in German.
    contentWidth: 460
    title: qsTr("What about the %Ln photo(s) you took out?", "", root.keys.length)
    text: [qsTr("%Ln photo(s) are still in your library.", "", root.keys.length),
           root.shared ? qsTr("Items of the shared library disappear for every member. Any member can restore what is in the trash until it is deleted for good.")
                       : qsTr("Items in the trash can be restored until they are deleted for good."),
           root.foreign > 0 ? qsTr("%Ln more are not in your libraries and stay in the album.", "", root.foreign) : ""
          ].filter(part => part !== "").join(" ")
    otherText: qsTr("Leave in the library")
    acceptText: qsTr("Move %Ln to the trash", "", root.keys.length)
    destructive: true
}
