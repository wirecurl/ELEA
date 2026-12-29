import QtQuick
import Elea

// Asks what a link to an album is to be like, a new one or one there is. Stays open until the server has it.
AppDialog {
    id: root

    required property AlbumLinks links
    // The one to change, as in AlbumLinks.links when the user began; null for a new one.
    property var link: null
    // What the album shows later is not known yet, so the user is asked first. Nobody adds to one that fills itself.
    property bool smart: false
    // Whether a link of this server can keep the place to itself.
    property bool choosesFiles: Library.choosesLinkFiles
    // Why the last try failed; empty while nothing did.
    property string failure

    // A day the link has already may be over.
    readonly property bool past: expires.checked && lastDay.day < Qt.formatDate(new Date(), Qt.ISODate)
                                 && lastDay.day !== root.link?.lastDay
    readonly property bool over: root.link?.expired === true && lastDay.day === root.link.lastDay
    readonly property bool keepsPassword: root.link?.password === true && password.text === ""
    readonly property int passwordLength: root.links.passwordLength(password.text)

    function ask(link: var) {
        root.link = link
        root.open()
    }

    function draft(): linkDraft {
        return {
            label: label.text,
            lastDay: expires.checked ? lastDay.day : "",
            isProtected: protects.checked,
            password: password.text,
            downloads: downloads.checked,
            // Where there is no choice, a link stays as it is and a new one names none.
            originals: root.choosesFiles ? originals.checked : root.link?.originals === true,
            access: adds.checked ? AlbumLinks.Access.Add : showsAndAdds.checked ? AlbumLinks.Access.ViewAndAdd : AlbumLinks.Access.View
        }
    }

    function create(acceptsFuturePhotos: bool) {
        root.failure = ""
        root.links.create(root.draft(), acceptsFuturePhotos)
    }

    title: root.link ? qsTr("Edit link") : qsTr("New link")
    acceptText: root.link ? qsTr("Save") : qsTr("Create link")
    acceptable: !root.busy && !root.past
                && (!protects.checked || root.keepsPassword || root.passwordLength >= 10 && root.passwordLength <= 1024)
    waits: true
    busy: root.links.busy
    onAboutToShow: {
        const suggested = new Date()
        suggested.setDate(suggested.getDate() + 30)
        const link = root.link
        lastDay.day = link?.lastDay || Qt.formatDate(suggested, Qt.ISODate)
        root.failure = ""
        label.text = link?.label ?? ""
        shows.checked = !link || link.access === AlbumLinks.Access.View
        showsAndAdds.checked = link?.access === AlbumLinks.Access.ViewAndAdd
        adds.checked = link?.access === AlbumLinks.Access.Add
        expires.checked = !link || link.lastDay !== ""
        protects.checked = link?.password === true
        downloads.checked = link?.downloads === true
        bare.checked = link?.originals !== true
        originals.checked = link?.originals === true
        label.forceActiveFocus()
    }
    onClosed: password.clear()
    onFailureChanged: if (root.failure !== "") scroll.reached = problem
    onApplied: {
        if (root.link) {
            root.failure = ""
            root.links.change(root.link, root.draft())
        } else if (root.smart)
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
                    // The server takes 100 characters, and some count twice here; what a link is called stays whole.
                    maximumLength: Math.max(100, root.link?.label.length ?? 0)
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
                spacing: 10
                visible: !root.smart
                Accessible.role: Accessible.Grouping
                Accessible.name: accessTitle.text

                AppLabel {
                    id: accessTitle
                    width: parent.width
                    text: qsTr("Whoever has the link can")
                    wrapMode: Text.Wrap
                    color: Theme.text
                    font.pixelSize: 14
                }
                DescribedRadioButton {
                    id: shows
                    objectName: "shows"
                    width: parent.width
                    text: qsTr("See the album")
                    description: qsTr("Nobody can add anything.")
                }
                DescribedRadioButton {
                    id: showsAndAdds
                    objectName: "showsAndAdds"
                    width: parent.width
                    // A link keeps what it has.
                    enabled: !root.links.refusesGuests || root.link?.access === AlbumLinks.Access.ViewAndAdd
                    text: qsTr("See the album and add photos")
                    description: qsTr("What guests send, only you see at first. What you accept goes into the album.")
                }
                DescribedRadioButton {
                    id: adds
                    objectName: "adds"
                    width: parent.width
                    enabled: !root.links.refusesGuests || root.link?.access === AlbumLinks.Access.Add
                    text: qsTr("Only add photos")
                    description: qsTr("Guests see the name of the album, but none of the photos in it. What they send waits for you.")
                }
                GuestsNote {
                    refused: root.links.refusesGuests
                    adds: !shows.checked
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
                    text: root.past ? qsTr("Choose today or a later day.")
                          : root.over ? qsTr("The link no longer works. It works again once you choose a later day or turn this off.")
                          : qsTr("The link works until the end of this day.")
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
                          : root.link?.password ? qsTr("This link has a password. Leave this empty to keep it. A new one asks everyone for it again.")
                          : qsTr("At least 10 characters. Send it separately from the link.")
                    color: password.invalid ? Theme.danger : Theme.secondaryText
                }
            }
            Column {
                width: parent.width
                spacing: 6
                visible: !adds.checked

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
                id: problem
                text: root.failure
                color: Theme.danger
                Accessible.role: Accessible.AlertMessage
            }
        }
    }
}
