import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// Connects the app to an Elea server with a username and password, or to Immich with an API key. Shown again,
// filled in, when the server signed this computer out.
Rectangle {
    id: root

    property string problem: Library.expired ? Library.describe(Library.Problem.SignedOut) : ""
    property int backend: Library.expired ? Library.backend : Library.Backend.Elea
    readonly property bool elea: backend === Library.Backend.Elea
    readonly property bool busy: Library.signingIn || Library.signingOut
    readonly property bool complete: server.text.trim() !== ""
                                     && (elea ? username.text.trim() !== "" && password.text !== "" : key.text.trim() !== "")

    color: "#0d0d10"

    function connect() {
        if (!complete || busy)
            return
        root.problem = ""
        if (root.elea)
            Library.signInElea(server.text, username.text, password.text)
        else
            Library.signIn(server.text, key.text, !allowChanges.checked)
    }

    Connections {
        target: Library
        function onSignInFailed(problem, details) {
            root.problem = Library.describe(problem)
        }
        function onSignOutFailed(problem, details) {
            root.problem = qsTr("Could not sign out.") + " " + Library.describe(problem)
        }
    }

    ColumnLayout {
        anchors.centerIn: parent
        width: Math.min(420, parent.width - 2 * Theme.margin)
        spacing: 14

        Label {
            Layout.fillWidth: true
            text: Library.expired ? qsTr("Sign In Again") : qsTr("Sign In")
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

        SegmentedControl {
            visible: !Library.expired
            options: [
                { value: Library.Backend.Elea, label: qsTr("%1 Server").arg(Application.displayName) },
                { value: Library.Backend.Immich, label: qsTr("Immich") }
            ]
            current: root.backend
            onChosen: value => {
                root.backend = value
                root.problem = ""
            }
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
            text: Library.expired ? Library.server : ""
            placeholderText: qsTr("https://photos.example.com")
            inputMethodHints: Qt.ImhUrlCharactersOnly | Qt.ImhNoAutoUppercase
            enabled: !root.busy
            focus: !Library.expired
            onAccepted: (root.elea ? username : key).forceActiveFocus()
        }

        Label {
            Layout.topMargin: 4
            visible: root.elea
            text: qsTr("Username")
            color: Theme.secondaryText
            font.pixelSize: 12
            font.weight: Font.DemiBold
        }

        TextField {
            id: username
            Layout.fillWidth: true
            visible: root.elea
            text: Library.expired ? Library.login : ""
            inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText
            enabled: !root.busy
            onAccepted: password.forceActiveFocus()
        }

        Label {
            Layout.topMargin: 4
            visible: root.elea
            text: qsTr("Password")
            color: Theme.secondaryText
            font.pixelSize: 12
            font.weight: Font.DemiBold
        }

        TextField {
            id: password
            Layout.fillWidth: true
            visible: root.elea
            echoMode: TextInput.Password
            inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
            enabled: !root.busy
            focus: Library.expired
            onAccepted: root.connect()
        }

        Label {
            Layout.topMargin: 4
            visible: !root.elea
            text: qsTr("API key")
            color: Theme.secondaryText
            font.pixelSize: 12
            font.weight: Font.DemiBold
        }

        TextField {
            id: key
            Layout.fillWidth: true
            visible: !root.elea
            placeholderText: qsTr("Created under Account settings → API keys")
            echoMode: TextInput.Password
            inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText
            enabled: !root.busy
            onAccepted: root.connect()
        }

        Switch {
            id: allowChanges
            Layout.topMargin: 4
            visible: !root.elea
            text: qsTr("Allow changes on the server")
            enabled: !root.busy
        }

        Label {
            Layout.fillWidth: true
            visible: !root.elea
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

            // Without signing in again, the copy of the library can only be removed.
            Button {
                visible: Library.expired
                flat: true
                text: qsTr("Sign Out…")
                enabled: !root.busy
                onClicked: signOut.open()
            }

            BusyIndicator {
                Layout.preferredWidth: 28
                Layout.preferredHeight: 28
                running: root.busy
                visible: running
            }

            Item { Layout.fillWidth: true }

            Button {
                text: qsTr("Connect")
                highlighted: true
                enabled: !root.busy && root.complete
                onClicked: root.connect()
            }
        }
    }

    SignOutDialog {
        id: signOut
    }
}
