import QtQuick
import QtQuick.Controls.Basic
import Elea

ApplicationWindow {
    id: window

    width: 1440
    height: 920
    minimumWidth: 720
    minimumHeight: 520
    visible: true
    color: "#000000"
    title: Application.displayName

    palette.window: "#141417"
    palette.windowText: Theme.text
    palette.base: Qt.rgba(1, 1, 1, 0.07)
    palette.text: Theme.text
    palette.button: Theme.control
    palette.buttonText: Theme.text
    palette.highlight: Theme.accent
    palette.highlightedText: "#ffffff"
    palette.placeholderText: Theme.tertiaryText
    palette.mid: Qt.rgba(1, 1, 1, 0.18)
    palette.dark: Qt.rgba(1, 1, 1, 0.3)
    palette.light: "#26262b"
    palette.midlight: "#1f1f24"
    palette.toolTipBase: "#2a2a30"
    palette.toolTipText: Theme.text

    // The ground of the one tip that all attached ones share, which takes it only once it is there. Its text is Qt's own.
    Rectangle {
        id: tipGround
        radius: 8
        color: window.palette.toolTipBase
        border.width: 1
        border.color: Theme.surfaceBorder
        Component.onCompleted: {
            ToolTip.toolTip.background = tipGround;
            (ToolTip.toolTip.contentItem as Text).textFormat = Text.PlainText
        }
    }
    Loader {
        anchors.fill: parent
        focus: true
        sourceComponent: Library.signedIn && !Library.expired ? shell : signInView
    }

    Component {
        id: shell
        Shell {
            focus: true
        }
    }

    Component {
        id: signInView
        SignInView {
            focus: true
        }
    }
}
