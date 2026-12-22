import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// Connects the app to an Immich server with an API key.
Rectangle {
    id: root

    property string problem

    color: "#0d0d10"

    Connections {
        target: Library
        function onSignInFailed(problem, details) {
            root.problem = Library.describe(problem)
        }
    }

    ColumnLayout {
        anchors.centerIn: parent
        width: Math.min(420, parent.width - 2 * Theme.margin)
        spacing: 14

        Label {
            Layout.fillWidth: true
            text: qsTr("Connect to Immich")
            color: Theme.text
            font.pixelSize: 28
            font.weight: Font.ExtraBold
            font.letterSpacing: -0.6
        }

        Label {
            Layout.fillWidth: true
            Layout.bottomMargin: 10
            text: qsTr("Your photos stay on your server. %1 keeps a copy of the library on this computer, so it opens instantly and works offline.").arg(Application.displayName)
            wrapMode: Text.Wrap
            color: Theme.secondaryText
            font.pixelSize: 14
            lineHeight: 1.15
        }

        Label {
            text: qsTr("Server address")
            color: Theme.secondaryText
            font.pixelSize: 12
            font.weight: Font.DemiBold
        }

        TextField {
            id: server
            Layout.fillWidth: true
            placeholderText: qsTr("https://photos.example.com")
            inputMethodHints: Qt.ImhUrlCharactersOnly | Qt.ImhNoAutoUppercase
            enabled: !Library.signingIn
            focus: true
            onAccepted: key.forceActiveFocus()
        }

        Label {
            Layout.topMargin: 4
            text: qsTr("API key")
            color: Theme.secondaryText
            font.pixelSize: 12
            font.weight: Font.DemiBold
        }

        TextField {
            id: key
            Layout.fillWidth: true
            placeholderText: qsTr("Created under Account settings → API keys")
            echoMode: TextInput.Password
            inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText
            enabled: !Library.signingIn
            onAccepted: connect.clicked()
        }

        Switch {
            id: allowChanges
            Layout.topMargin: 4
            text: qsTr("Allow changes on the server")
            enabled: !Library.signingIn
        }

        Label {
            Layout.fillWidth: true
            text: allowChanges.checked
                  ? qsTr("Favorites, albums, archive and trash change on the server too.")
                  : qsTr("Read-only: nothing on the server is ever changed or deleted.")
            wrapMode: Text.Wrap
            color: Theme.tertiaryText
            font.pixelSize: 12
        }

        Label {
            Layout.fillWidth: true
            visible: root.problem !== ""
            text: root.problem
            wrapMode: Text.Wrap
            color: Theme.danger
            font.pixelSize: 13
        }

        RowLayout {
            Layout.topMargin: 8
            Layout.fillWidth: true
            spacing: 12

            BusyIndicator {
                Layout.preferredWidth: 28
                Layout.preferredHeight: 28
                running: Library.signingIn
                visible: running
            }

            Item { Layout.fillWidth: true }

            Button {
                id: connect
                text: qsTr("Connect")
                highlighted: true
                enabled: !Library.signingIn && server.text.trim() !== "" && key.text.trim() !== ""
                onClicked: {
                    root.problem = ""
                    Library.signIn(server.text, key.text, !allowChanges.checked)
                }
            }
        }
    }
}
