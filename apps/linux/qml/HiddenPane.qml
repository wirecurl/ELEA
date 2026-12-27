import QtQuick
import QtQuick.Layouts
import Elea

// The area of what the user hides: what stands on its page while it is closed, and what is done to photos inside it.
Item {
    id: root

    // Whether the page can be seen; behind another one it closes.
    required property bool current
    // Whether a video plays, for which nobody has to move.
    required property bool playing
    readonly property bool open: area.open
    readonly property bool busy: area.busy

    signal told(string text)

    function lock() {
        area.lock()
    }

    function unhide(keys) {
        area.change(HiddenArea.Unhide, keys)
    }

    function trash(keys) {
        area.change(HiddenArea.Trash, keys)
    }

    function restore(keys) {
        area.change(HiddenArea.Restore, keys)
    }

    function deletePermanently(keys) {
        area.change(HiddenArea.Delete, keys)
    }

    onCurrentChanged: {
        if (!root.current)
            area.lock()
    }

    HiddenArea {
        id: area
        library: Library
        onOpenChanged: {
            password.clear()
            if (!area.open)
                area.forgetProblem()
        }
        onChanged: (action, count) => {
            switch (action) {
            case HiddenArea.Unhide:
                root.told(qsTr("%Ln item(s) shown again.", "", count))
                break
            case HiddenArea.Trash:
                root.told(qsTr("%Ln item(s) are in the trash and stay hidden.", "", count))
                break
            case HiddenArea.Restore:
                root.told(qsTr("%Ln item(s) restored. They stay hidden.", "", count))
                break
            case HiddenArea.Delete:
                root.told(qsTr("%Ln item(s) deleted permanently.", "", count))
                break
            }
        }
        onFailed: problem => root.told(Library.describeLive(problem))
    }

    Timer {
        interval: 20000
        repeat: true
        running: area.open && root.playing
        onTriggered: area.touch()
    }

    ColumnLayout {
        id: closed
        objectName: "hiddenClosed"
        anchors.centerIn: parent
        width: Math.min(420, root.width - 2 * Theme.margin)
        spacing: 10
        visible: !area.open

        function unlock() {
            if (password.text !== "")
                area.unlock(password.text)
        }

        AppLabel {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            text: qsTr("Locked")
            color: Theme.text
            font.pixelSize: 20
            font.weight: Font.Bold
        }
        AppLabel {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            text: qsTr("What you hide is only here. Unlock the page to see it. This protects you from people who use your open computer; the files are not encrypted.")
            color: Theme.secondaryText
            font.pixelSize: 14
        }
        AppLabel {
            Layout.topMargin: 8
            text: qsTr("Password of your %1 account").arg(Application.displayName)
            color: Theme.secondaryText
            font.pixelSize: 12
            font.weight: Font.DemiBold
        }
        AppTextField {
            id: password
            objectName: "hiddenPassword"
            Layout.fillWidth: true
            echoMode: TextInput.Password
            inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
            enabled: !area.busy
            focus: true
            invalid: area.problem === Library.Problem.WrongPassword
            Accessible.name: qsTr("Password of your %1 account").arg(Application.displayName)
            onTextEdited: area.forgetProblem()
            onAccepted: closed.unlock()
        }
        AppLabel {
            objectName: "hiddenProblem"
            Layout.fillWidth: true
            visible: area.problem !== Library.Problem.None
            wrapMode: Text.Wrap
            text: area.problem === Library.Problem.Offline
                  ? qsTr("What you hide is only on your server, which can’t be reached right now.") : Library.describe(area.problem)
            color: Theme.danger
            font.pixelSize: 13
        }
        MainButton {
            objectName: "hiddenUnlock"
            Layout.alignment: Qt.AlignRight
            text: qsTr("Unlock")
            enabled: !area.busy && password.text !== ""
            onClicked: closed.unlock()
        }
        LeadingText {
            Layout.topMargin: 8
            Layout.alignment: Qt.AlignHCenter
            iconName: "link"
            text: qsTr("Open in the browser")
            color: Theme.text
            onClicked: Qt.openUrlExternally(Library.server.replace(/\/$/, "") + "/hidden")
        }
        AppLabel {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            text: qsTr("If you sign in with a passkey or through a provider, you have no password to enter here.")
            color: Theme.tertiaryText
            font.pixelSize: 12
        }
    }
}
