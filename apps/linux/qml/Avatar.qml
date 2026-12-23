import QtQuick
import Elea

// The signed-in user: their profile picture, or their initials in the colour Immich gives them.
Item {
    id: root

    readonly property var colors: ({
        primary: "#4250af",
        pink: "#f472b6",
        red: "#ef4444",
        yellow: "#eab308",
        blue: "#3b82f6",
        green: "#16a34a",
        purple: "#9333ea",
        orange: "#ea580c",
        gray: "#4b5563",
        amber: "#d97706"
    })
    readonly property bool hasPicture: picture.status === Image.Ready

    Initials {
        anchors.fill: parent
        name: Library.userName
        color: root.colors[Library.avatarColor] ?? Theme.accent
        opacity: root.hasPicture ? 0 : 1
    }

    RoundedImage {
        id: picture
        anchors.fill: parent
        radius: width / 2
        placeholder: "transparent"
        source: Library.picture !== "" ? "image://asset/picture/" + encodeURIComponent(Library.picture) : ""
        sourceSize: Qt.size(root.width * 2, root.height * 2)
    }
}
