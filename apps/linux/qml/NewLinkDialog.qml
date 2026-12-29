import QtQuick
import Elea

// Asks what a new link to an album is to be like. Stays open until the server made it.
AppDialog {
    id: root

    required property AlbumLinks links
    // What the album shows later is not known yet, so the user is asked first.
    property bool smart: false
    // Whether a link of this server can keep the place to itself.
    property bool choosesFiles: Library.choosesLinkFiles
    // Why the last try failed; empty while nothing did.
    property string failure

    readonly property bool past: expires.checked && lastDay.day < Qt.formatDate(new Date(), Qt.ISODate)
    readonly property int passwordLength: root.links.passwordLength(password.text)

    function create(acceptsFuturePhotos: bool) {
        root.failure = ""
        root.links.create(label.text.trim(), expires.checked ? lastDay.day : "", protects.checked ? password.text : "",
                          downloads.checked, root.choosesFiles && originals.checked, acceptsFuturePhotos)
    }

    title: qsTr("New link")
    acceptText: qsTr("Create link")
    acceptable: !root.busy && !root.past && (!protects.checked || root.passwordLength >= 10 && root.passwordLength <= 1024)
    waits: true
    busy: root.links.busy
    onAboutToShow: {
        const suggested = new Date()
        suggested.setDate(suggested.getDate() + 30)
        lastDay.day = Qt.formatDate(suggested, Qt.ISODate)
        root.failure = ""
        label.clear()
        expires.checked = true
        protects.checked = false
        downloads.checked = false
        bare.checked = true
        label.forceActiveFocus()
    }
    onClosed: password.clear()
    onApplied: {
        if (root.smart)
            futureDialog.open()
        else
            root.create(false)
    }

    ConfirmDialog {
        id: futureDialog
        title: qsTr("Share photos you haven’t seen yet?")
        text: qsTr("Everybody with the link sees what the album shows now, and every photo that matches later, without anybody asking you. People and places are recognised automatically, and that can go wrong.")
        acceptText: qsTr("Create link")
        onAccepted: root.create(true)
    }

    component Hint: Paragraph {
        font.pixelSize: 13
    }

    contentItem: DialogScroll {
        id: scroll
        implicitWidth: 440
        room: root.parent.height

        Column {
            x: scroll.slack
            width: scroll.width
            spacing: 18
            enabled: !root.busy

            Column {
                width: parent.width
                spacing: 6

                AppTextField {
                    id: label
                    objectName: "label"
                    width: parent.width
                    // As long as the server takes.
                    maximumLength: 100
                    placeholderText: qsTr("Label")
                    Accessible.name: qsTr("Label")
                    onAccepted: if (root.acceptable) root.applied()
                }
                Hint {
                    text: qsTr("Optional. Only you see it, such as whom you sent the link to.")
                }
            }
            Column {
                width: parent.width
                spacing: 6

                AppSwitch {
                    id: expires
                    objectName: "expires"
                    text: qsTr("Expires")
                }
                DayField {
                    id: lastDay
                    objectName: "lastDay"
                    visible: expires.checked
                    label: qsTr("Last day")
                    day: ""
                    text: root.links.dayText(lastDay.day)
                    onChosen: chosen => lastDay.day = chosen
                }
                Hint {
                    visible: expires.checked
                    text: root.past ? qsTr("Choose today or a later day.") : qsTr("The link works until the end of this day.")
                    color: root.past ? Theme.danger : Theme.secondaryText
                }
            }
            Column {
                width: parent.width
                spacing: 6

                AppSwitch {
                    id: protects
                    objectName: "protects"
                    text: qsTr("Ask for a password")
                    onToggled: if (checked) password.forceActiveFocus()
                }
                AppTextField {
                    id: password
                    objectName: "password"
                    width: parent.width
                    visible: protects.checked
                    echoMode: TextInput.Password
                    inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
                    invalid: root.passwordLength > 1024
                    placeholderText: qsTr("Password")
                    Accessible.name: qsTr("Password")
                    onAccepted: if (root.acceptable) root.applied()
                }
                Hint {
                    visible: protects.checked
                    text: password.invalid ? qsTr("This password is too long.")
                                           : qsTr("At least 10 characters. Send it separately from the link.")
                    color: password.invalid ? Theme.danger : Theme.secondaryText
                }
            }
            Column {
                width: parent.width
                spacing: 6

                AppSwitch {
                    id: downloads
                    objectName: "downloads"
                    text: qsTr("Allow downloads")
                }
                Hint {
                    visible: !root.choosesFiles
                    text: qsTr("Visitors can download the originals. Downloaded files keep all their metadata, including where they were taken.")
                }
                Column {
                    width: parent.width
                    topPadding: 4
                    spacing: 10
                    visible: root.choosesFiles && downloads.checked
                    Accessible.role: Accessible.Grouping
                    Accessible.name: qsTr("Downloaded files")

                    DescribedRadioButton {
                        id: bare
                        objectName: "bare"
                        width: parent.width
                        text: qsTr("Without place and camera data")
                        description: qsTr("The files tell only the capture time, artist and copyright. Photos come as JPEG, videos in their light version.")
                    }
                    DescribedRadioButton {
                        id: originals
                        objectName: "originals"
                        width: parent.width
                        text: qsTr("Originals with all their metadata, also the place")
                        description: qsTr("Whoever has the link can see where you were.")
                    }
                }
            }
            Paragraph {
                text: root.failure
                color: Theme.danger
                Accessible.role: Accessible.AlertMessage
            }
        }
    }
}
