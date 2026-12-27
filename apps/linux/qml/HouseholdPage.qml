pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// The shared library: its members and invitations, which of the user's new photos go into it on their own, and the
// way in and out.
LibraryPage {
    id: root

    required property Household household
    property string backTitle
    readonly property bool canChange: !household.busy && !Library.expired

    signal back

    function dateText(date) {
        return date.toLocaleDateString(Qt.locale(), Locale.LongFormat)
    }

    component Heading: AppLabel {
        width: parent ? parent.width : 0
        wrapMode: Text.Wrap
        color: Theme.text
        font.pixelSize: 18
        font.weight: Font.Bold
        font.letterSpacing: -0.3
    }

    // A heading with what adds to the list below it at its right end.
    component ListHeading: Item {
        property alias text: heading.text
        default property alias tools: trailing.data
        width: parent ? parent.width : 0
        height: Math.max(heading.height, trailing.height)

        Heading {
            id: heading
            width: parent.width - trailing.width - 12
            anchors.verticalCenter: parent.verticalCenter
        }
        Row {
            id: trailing
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
        }
    }

    component Detail: AppLabel {
        width: parent ? parent.width : 0
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 14
        lineHeight: 1.15
    }

    // Rows on one raised ground.
    component Group: Rectangle {
        default property alias rows: list.data
        width: parent ? parent.width : 0
        height: list.implicitHeight + 12
        radius: 14
        color: Qt.rgba(1, 1, 1, 0.05)

        Column {
            id: list
            y: 6
            width: parent.width
        }
    }

    component PersonRow: Item {
        id: person
        required property string name
        property string detail
        property string badge
        width: parent ? parent.width : 0
        height: Math.max(56, texts.implicitHeight + 20)
        opacity: detail === "" ? 1 : 0.8

        Initials {
            id: disc
            x: 16
            anchors.verticalCenter: parent.verticalCenter
            width: 36
            height: 36
            name: person.name
            color: person.detail === "" ? Theme.accent : Theme.controlHover
        }
        Column {
            id: texts
            anchors.left: disc.right
            anchors.leftMargin: 14
            anchors.right: badge.left
            anchors.rightMargin: 14
            anchors.verticalCenter: parent.verticalCenter
            spacing: 2

            AppLabel {
                width: parent.width
                text: person.name
                elide: Text.ElideRight
                color: Theme.text
                font.pixelSize: 15
                font.weight: Font.Medium
            }
            AppLabel {
                width: parent.width
                visible: text !== ""
                text: person.detail
                wrapMode: Text.Wrap
                color: Theme.secondaryText
                font.pixelSize: 13
            }
        }
        AppLabel {
            id: badge
            anchors.right: parent.right
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            text: person.badge
            color: Theme.secondaryText
            font.pixelSize: 13
        }
    }

    title: qsTr("Shared Library")

    Flickable {
        id: scroll
        anchors.fill: parent
        topMargin: Theme.headerHeight + 16
        bottomMargin: 130
        contentHeight: content.implicitHeight
        boundsBehavior: Flickable.StopAtBounds
        focus: true
        ScrollBar.vertical: PageScrollBar {}
        Keys.onUpPressed: scroll.flick(0, 600)
        Keys.onDownPressed: scroll.flick(0, -600)

        SmoothScroll { flickable: scroll }

        Column {
            id: content
            anchors.horizontalCenter: parent.horizontalCenter
            width: Math.min(640, parent.width - 2 * Theme.margin)
            spacing: 32

            Repeater {
                model: root.household.member ? [] : root.household.received

                Group {
                    id: invitation
                    required property var modelData

                    Column {
                        x: 20
                        width: parent.width - 40
                        topPadding: 12
                        bottomPadding: 12
                        spacing: 8

                        Heading {
                            text: qsTr("%1 invited you into the shared library.").arg(invitation.modelData.invitedBy)
                        }
                        Detail {
                            text: qsTr("Sent on %1. Once you join, you see everything in it and can add to it.").arg(root.dateText(invitation.modelData.createdAt))
                        }
                        Row {
                            topPadding: 8
                            spacing: 8

                            IconButton {
                                text: qsTr("Decline")
                                enabled: root.canChange
                                fill: Theme.control
                                onClicked: root.household.decline(invitation.modelData.id)
                            }
                            MainButton {
                                text: qsTr("Join")
                                enabled: root.canChange
                                onClicked: root.household.join(invitation.modelData.id)
                            }
                        }
                    }
                }
            }

            Column {
                width: parent.width
                visible: !root.household.member && root.household.received.length === 0
                spacing: 10

                Heading { text: qsTr("You are not in a shared library") }
                Detail {
                    text: qsTr("One library for the household: every member sees, edits and adds to it. Create it and invite the others, or ask a member to invite you. Your personal library stays yours.")
                }
                Item { width: 1; height: 4 }
                MainButton {
                    text: qsTr("Create shared library")
                    enabled: root.canChange
                    onClicked: createDialog.open()
                }
            }

            Column {
                width: parent.width
                visible: root.household.member
                spacing: 12

                Item {
                    width: parent.width
                    height: name.implicitHeight

                    AppLabel {
                        id: name
                        anchors.left: parent.left
                        anchors.right: rename.left
                        anchors.rightMargin: 12
                        text: root.household.name
                        elide: Text.ElideRight
                        color: Theme.text
                        font.pixelSize: 28
                        font.weight: Font.ExtraBold
                        font.letterSpacing: -0.6
                    }
                    IconButton {
                        id: rename
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        iconName: "pencil"
                        tip: qsTr("Rename…")
                        enabled: root.canChange
                        onClicked: renameDialog.open()
                    }
                }
                Detail {
                    text: qsTr("One library for the household: every member sees, edits and adds to it. Your personal library stays yours.")
                }
            }

            Column {
                width: parent.width
                visible: root.household.member
                spacing: 12

                ListHeading {
                    text: qsTr("Members")

                    IconButton {
                        iconName: "person-add"
                        tip: qsTr("Invite someone…")
                        enabled: root.canChange
                        onClicked: inviteDialog.open()
                    }
                }
                Group {
                    Repeater {
                        model: root.household.members
                        PersonRow {
                            required property var modelData
                            name: modelData.name
                            badge: modelData.isUser ? qsTr("You") : ""
                        }
                    }
                    Repeater {
                        model: root.household.sent
                        PersonRow {
                            required property var modelData
                            name: modelData.user
                            detail: qsTr("Invited by %1 on %2. Joins once they accept.").arg(modelData.invitedBy).arg(root.dateText(modelData.createdAt))
                        }
                    }
                }
            }

            Column {
                width: parent.width
                visible: root.household.member
                spacing: 12

                ListHeading {
                    text: qsTr("Sharing automatically")

                    IconButton {
                        visible: root.household.rules.length > 0
                        iconName: "plus"
                        tip: qsTr("Add rule…")
                        enabled: root.canChange && root.household.canAddRule
                        onClicked: ruleDialog.edit(root.household.rules.length, null)
                    }
                }
                Detail {
                    text: qsTr("New photos and videos that match a rule go into the shared library as they arrive. You can always move things by hand.")
                }
                Detail {
                    visible: text !== ""
                    text: !root.household.rulesKnown ? qsTr("Your rules show once the server can be reached.")
                          : root.household.rules.length === 0 ? qsTr("No rules: nothing is shared automatically.") : ""
                    color: Theme.text
                }
                Group {
                    visible: root.household.rules.length > 0

                    Repeater {
                        model: root.household.rules

                        AbstractButton {
                            id: rule
                            required property int index
                            required property var modelData
                            readonly property string scope: modelData.cameraOnly ? qsTr("Only camera photos") : qsTr("All photos and videos")
                            readonly property string since: {
                                if (modelData.start === "")
                                    return qsTr("Whenever they were taken")
                                const [year, month, day] = modelData.start.split("-").map(Number)
                                return qsTr("Taken from %1 on").arg(root.dateText(new Date(year, month - 1, day)))
                            }
                            width: parent ? parent.width : 0
                            height: 60
                            enabled: root.canChange
                            hoverEnabled: true
                            focusPolicy: Qt.TabFocus
                            leftPadding: 16
                            rightPadding: removeRule.width + 24
                            Accessible.name: rule.scope + ", " + rule.since
                            Accessible.description: qsTr("Edit rule")
                            onClicked: ruleDialog.edit(rule.index, rule.modelData)

                            background: Rectangle {
                                anchors.fill: parent
                                anchors.leftMargin: 6
                                anchors.rightMargin: 6
                                radius: 10
                                color: rule.down ? Theme.controlPressed : rule.hovered ? Theme.controlHover : "transparent"
                                border.width: rule.visualFocus ? 2 : 0
                                border.color: Theme.accent
                            }
                            contentItem: ColumnLayout {
                                spacing: 2

                                Item { Layout.fillHeight: true }

                                AppLabel {
                                    Layout.fillWidth: true
                                    text: rule.scope
                                    elide: Text.ElideRight
                                    color: Theme.text
                                    font.pixelSize: 15
                                    font.weight: Font.Medium
                                }
                                AppLabel {
                                    Layout.fillWidth: true
                                    text: rule.since
                                    elide: Text.ElideRight
                                    color: Theme.secondaryText
                                    font.pixelSize: 13
                                }
                                Item { Layout.fillHeight: true }
                            }
                            IconButton {
                                id: removeRule
                                anchors.right: parent.right
                                anchors.rightMargin: 10
                                anchors.verticalCenter: parent.verticalCenter
                                iconName: "trash"
                                tip: qsTr("Remove rule")
                                Accessible.description: rule.scope + ", " + rule.since
                                onClicked: root.household.removeRule(rule.index)
                            }
                        }
                    }
                }
                MainButton {
                    visible: root.household.rules.length === 0
                    text: qsTr("Add rule…")
                    enabled: root.canChange && root.household.canAddRule
                    onClicked: ruleDialog.edit(0, null)
                }
                Detail {
                    visible: root.household.rulesKnown && !root.household.canAddRule
                    text: qsTr("No more rules can be added.")
                    font.pixelSize: 13
                }
            }

            IconButton {
                readonly property bool last: root.household.members.length < 2
                visible: root.household.member
                text: last ? qsTr("Dissolve the shared library…") : qsTr("Leave the shared library…")
                color: Theme.danger
                enabled: root.canChange
                fill: Theme.control
                onClicked: leaveDialog.open()
            }
        }
    }

    Item {
        width: parent.width
        height: Theme.headerHeight

        HeaderGlass {
            anchors.fill: parent
            content: scroll
            ground: root.ground
        }

        IconButton {
            id: backButton
            x: 16
            anchors.verticalCenter: parent.verticalCenter
            height: 44
            iconName: "back"
            text: root.backTitle
            onClicked: root.back()
        }
        PageTitle {
            anchors.left: backButton.right
            anchors.leftMargin: 12
            anchors.verticalCenter: parent.verticalCenter
            title: root.title
        }
        AppBusyIndicator {
            anchors.right: parent.right
            anchors.rightMargin: Theme.margin + root.accountSpace
            anchors.verticalCenter: parent.verticalCenter
            width: 28
            height: 28
            running: root.household.busy
            visible: running
        }
    }

    NameDialog {
        id: createDialog
        title: qsTr("Create shared library")
        acceptText: qsTr("Create")
        onChosen: name => root.household.create(name)
    }
    NameDialog {
        id: renameDialog
        title: qsTr("Rename the shared library")
        acceptText: qsTr("Rename")
        name: root.household.name
        onChosen: name => root.household.rename(name)
    }
    InviteDialog {
        id: inviteDialog
        household: root.household
    }
    LeaveDialog {
        id: leaveDialog
        household: root.household
    }
    RuleDialog {
        id: ruleDialog
        household: root.household
    }

    Shortcut { sequences: [StandardKey.Cancel]; enabled: root.current; onActivated: root.back() }
}
