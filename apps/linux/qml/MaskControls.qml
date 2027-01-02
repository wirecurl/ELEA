pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import Elea

// The masks of a photo, and what the chosen one of them changes.
ColumnLayout {
    id: root

    required property PhotoEditor editor
    required property MaskTool tool
    required property string brushKey
    required property string removeKey
    // Whether the server takes a range of colours, and whether the next click on the photo says which.
    required property bool colours
    required property bool tinting
    // Whether it knows masks of several shapes, and all but a range.
    required property bool joins
    // Whether masks can be of the subject of the photo and of its sky: it is known, or there is a server to find it. The
    // persons in it are asked for each time.
    required property bool finds
    required property bool findsSky
    required property bool findsPersons
    // Whether the user could have the server find it, and is to hear of that.
    required property bool missesSubject
    required property bool missesSky
    required property bool missesPersons
    readonly property bool has: root.tool.chosen >= 0 && !root.tool.begins
    readonly property bool canJoin: root.joins && root.has
    readonly property bool several: root.has && root.tool.shapes.length > 1
    readonly property string shapesProblem: root.problem(root.tool.shapesFull)
    readonly property var kinds: [
        { value: MaskTool.Kind.Gradient, name: "Gradient", label: root.kindName(MaskTool.Kind.Gradient), icon: "square-axis-horizontal" },
        { value: MaskTool.Kind.Circle, name: "Circle", label: root.kindName(MaskTool.Kind.Circle), icon: "circle-dashed" },
        { value: MaskTool.Kind.Brush, name: "Brush", label: root.kindName(MaskTool.Kind.Brush), icon: "brush" },
        { value: MaskTool.Kind.Subject, name: "Subject", label: root.kindName(MaskTool.Kind.Subject), icon: "focus" },
        { value: MaskTool.Kind.Background, name: "Background", label: root.kindName(MaskTool.Kind.Background), icon: "wallpaper" },
        { value: MaskTool.Kind.Sky, name: "Sky", label: root.kindName(MaskTool.Kind.Sky), icon: "cloud" },
        { value: MaskTool.Kind.AroundSky, name: "AroundSky", label: root.kindName(MaskTool.Kind.AroundSky), icon: "mountain" },
        { value: MaskTool.Kind.Person, name: "Person", label: root.kindName(MaskTool.Kind.Person), icon: "person" },
        { value: MaskTool.Kind.AroundPerson, name: "AroundPerson", label: root.kindName(MaskTool.Kind.AroundPerson), icon: "person-off" },
        { value: MaskTool.Kind.Everyone, name: "Everyone", label: root.kindName(MaskTool.Kind.Everyone), icon: "people" },
        { value: MaskTool.Kind.AroundEveryone, name: "AroundEveryone", label: root.kindName(MaskTool.Kind.AroundEveryone), icon: "wallpaper" }
    ]
    readonly property var joinings: [
        { value: MaskTool.Joining.Add, name: "joinAdd", label: qsTr("Add"), icon: "squares-unite" },
        { value: MaskTool.Joining.Subtract, name: "joinSubtract", label: qsTr("Subtract"), icon: "squares-subtract" },
        { value: MaskTool.Joining.Within, name: "joinWithin", label: qsTr("Only within"), icon: "squares-intersect" }
    ]
    readonly property var amounts: [
        { value: EditAmount.Setting.Exposure, label: qsTr("Exposure"), step: 0.05 },
        { value: EditAmount.Setting.Contrast, label: qsTr("Contrast") },
        { value: EditAmount.Setting.Highlights, label: qsTr("Highlights") },
        { value: EditAmount.Setting.Shadows, label: qsTr("Shadows") },
        { value: EditAmount.Setting.Whites, label: qsTr("Whites") },
        { value: EditAmount.Setting.Blacks, label: qsTr("Blacks") },
        { value: EditAmount.Setting.Temperature, label: qsTr("Temperature"), track: Theme.temperatures },
        { value: EditAmount.Setting.Tint, label: qsTr("Tint"), track: Theme.tints },
        { value: EditAmount.Setting.Saturation, label: qsTr("Saturation") },
        { value: EditAmount.Setting.Texture, label: qsTr("Texture") },
        { value: EditAmount.Setting.Clarity, label: qsTr("Clarity") },
        { value: EditAmount.Setting.Dehaze, label: qsTr("Dehaze") }
    ]

    // The user wants to be rid of the chosen mask, or of its chosen shape.
    signal removed()
    signal shapeRemoved()
    signal tintingToggled()
    // What a screen reader is to say, also while something else is shown than this.
    signal told(text: string)

    function kindName(kind: int): string {
        switch (kind) {
        case MaskTool.Kind.Gradient:
            return qsTr("Gradient")
        case MaskTool.Kind.Circle:
            return qsTr("Circle")
        case MaskTool.Kind.Subject:
            return qsTr("Subject")
        case MaskTool.Kind.Background:
            return qsTr("Background")
        case MaskTool.Kind.Sky:
            return qsTr("Sky")
        case MaskTool.Kind.AroundSky:
            return qsTr("Everything but the sky")
        case MaskTool.Kind.Person:
            return qsTr("Person")
        case MaskTool.Kind.AroundPerson:
            return qsTr("Everything but one person")
        case MaskTool.Kind.Everyone:
            return qsTr("All people")
        case MaskTool.Kind.AroundEveryone:
            return qsTr("Everything but the people")
        default:
            return qsTr("Brush")
        }
    }

    // Whether the name already says that it is everything around something.
    function isNamedAround(kind: int): bool {
        return kind === MaskTool.Kind.Background || kind === MaskTool.Kind.AroundSky || kind === MaskTool.Kind.AroundPerson
                || kind === MaskTool.Kind.AroundEveryone
    }

    function maskName(index: int): string {
        const name = root.tool.names[index]
        if (name === undefined)
            return ""
        return name.kind === MaskTool.Kind.AroundPerson ? qsTr("Everything but person %1").arg(name.number)
                                                        : root.kindName(name.kind) + " " + name.number
    }

    // What the shape does to those before it and its kind, with a number where that alone does not tell.
    function shapeName(index: int): string {
        const shape = root.tool.shapes[index]
        if (shape === undefined)
            return ""
        const kind = root.kindName(shape.kind)
        const name = index === 0 ? kind : root.joinings[shape.joining].label + ": " + kind
        return shape.number > 0 ? name + " " + shape.number : name
    }

    // Why there can be no more; empty when there can.
    function problem(full: int): string {
        switch (full) {
        case MaskTool.Full.Masks:
            return qsTr("A photo has at most %n masks.", "", root.tool.most)
        case MaskTool.Full.Parts:
            return qsTr("A mask has at most %n shapes.", "", root.tool.mostOfMask)
        case MaskTool.Full.Shapes:
            return qsTr("The masks of a photo have at most %n shapes together.", "", root.tool.mostShapes)
        case MaskTool.Full.Subjects:
            return qsTr("The masks of a photo can be of two selections of subject, sky and persons at most. Delete one of these masks first.")
        case MaskTool.Full.OtherSubject:
            return qsTr("A mask is of only one of these: the subject, the sky or one person. Add a mask of its own for this.")
        default:
            return ""
        }
    }

    // Why there can be no mask, or no further shape, of what is found in the photo. What is in the way of all of them is said
    // below all of them.
    function whyNot(finds: bool, misses: bool, full: int, ownFull: int): string {
        if (!finds)
            return misses ? qsTr("Not set up yet. In the browser, the administration says what is missing under “Subject selection”.") : ""
        return full === MaskTool.Full.Nothing ? root.problem(ownFull) : ""
    }

    // Why the server found no sky.
    function skyProblem(problem: int): string {
        switch (problem) {
        case Library.Problem.SubjectsDisabled:
            return qsTr("Finding the sky is turned off on this server.")
        case Library.Problem.SubjectsNotReady:
            return qsTr("The models that find the sky are not on the server yet. Try again later.")
        case Library.Problem.TooManySubjects:
            return qsTr("Too many photos are waiting to have their sky found. Try again in a moment.")
        case Library.Problem.ServerMemoryLow:
            return qsTr("The server has too little free memory to find the sky right now. Try again later.")
        case Library.Problem.SubjectFailed:
            return qsTr("The sky of the photo could not be looked for. Try again.")
        default:
            return Library.describeLive(problem)
        }
    }

    // And why it told nobody apart.
    function personsProblem(problem: int): string {
        switch (problem) {
        case Library.Problem.SubjectsDisabled:
            return qsTr("Telling persons apart is turned off on this server.")
        case Library.Problem.SubjectsNotReady:
            return qsTr("The models that tell persons apart are not on the server yet. Try again later.")
        case Library.Problem.TooManySubjects:
            return qsTr("Too many photos are waiting to have their persons told apart. Try again in a moment.")
        case Library.Problem.ServerMemoryLow:
            return qsTr("The server has too little free memory to tell persons apart right now. Try again later.")
        case Library.Problem.SubjectFailed:
            return qsTr("The persons in the photo could not be looked for. Try again.")
        default:
            return Library.describeLive(problem)
        }
    }

    readonly property string searchText: {
        const ofSky = root.tool.sought === MaskTool.Kind.Sky
        const ofPersons = root.tool.sought === MaskTool.Kind.Person
        switch (root.tool.search) {
        case MaskTool.Search.Running:
            return ofPersons ? qsTr("Looking for persons …") : ofSky ? qsTr("Looking for the sky …") : qsTr("Looking for the subject …")
        case MaskTool.Search.NothingClear:
            return ofPersons ? qsTr("No persons were found in this photo. You can paint over somebody with the brush instead.")
                 : ofSky ? qsTr("No sky was found in this photo. If that is wrong, you can paint over it with the brush instead.")
                         : qsTr("No clear subject was found in this photo. You can paint over it with the brush instead.")
        case MaskTool.Search.Alone:
            return qsTr("Only one person was found in this photo. Choose “Subject” or “Background” for them instead.")
        case MaskTool.Search.Failed:
            return ofPersons ? root.personsProblem(root.tool.searchProblem)
                 : ofSky ? root.skyProblem(root.tool.searchProblem) : Library.describeLive(root.tool.searchProblem)
        case MaskTool.Search.NoRoom:
            return root.problem(root.tool.searchFull)
        default:
            return ""
        }
    }

    spacing: 6
    onVisibleChanged: if (visible) root.editor.expectDetail()
    onSearchTextChanged: if (root.searchText !== "") root.told(root.searchText)

    Connections {
        target: root.tool
        function onSubjectAdded() {
            root.told(root.tool.sought === MaskTool.Kind.Person ? root.maskName(root.tool.chosen)
                    : root.tool.sought === MaskTool.Kind.Sky ? qsTr("The sky was found.") : qsTr("The subject was found."))
        }
        function onSearchChanged() {
            if (!root.tool.choosing)
                return
            root.told(qsTr("%n person(s) in the photo", "", root.tool.persons.length))
            // They would stay open over the choice.
            addMenu.close()
            maskMenu.close()
        }
    }

    component Tool: IconButton {
        implicitHeight: 36
        leftPadding: 8
        rightPadding: 8
    }
    component Toggle: Tool {
        required property bool on

        fill: on ? Theme.controlPressed : "transparent"
        Accessible.checkable: true
        Accessible.checked: on
    }
    component Note: AppLabel {
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        color: Theme.secondaryText
        font.pixelSize: 13
    }

    // A mask of something that is found in the photo.
    component FoundItem: AppMenuItem {
        id: foundItem

        required property int place
        required property int full
        readonly property var kind: root.kinds[foundItem.place]

        objectName: "add" + foundItem.kind.name
        enabled: foundItem.full === MaskTool.Full.Nothing
        iconName: foundItem.kind.icon
        text: foundItem.kind.label
        onTriggered: root.tool.add(foundItem.kind.value)
    }

    // What a further shape may do to those before it.
    component JoiningItem: AppMenuItem {
        id: joiningItem

        required property int place
        readonly property var facts: root.joinings[joiningItem.place]

        objectName: joiningItem.facts.name
        visible: maskMenu.further
        iconName: joiningItem.facts.icon
        text: joiningItem.facts.label
        tickable: true
        ticked: root.tool.joining === joiningItem.facts.value
        onTriggered: root.tool.joining = joiningItem.facts.value
    }

    // Whether a mask is left in a range or in everything but that.
    component Sides: Flow {
        id: sides

        required property string only
        required property string others
        required property bool isBut

        signal turned(isBut: bool)

        Layout.fillWidth: true
        spacing: 6

        Choice {
            objectName: "only"
            text: sides.only
            chosen: !sides.isBut
            onClicked: sides.turned(false)
        }
        Choice {
            objectName: "but"
            text: sides.others
            chosen: sides.isBut
            onClicked: sides.turned(true)
        }
    }

    RowLayout {
        Layout.fillWidth: true

        AppLabel {
            Layout.fillWidth: true
            text: qsTr("Masks")
            color: Theme.text
            font.pixelSize: 14
            font.weight: Font.Medium
        }
        Tool {
            id: addButton
            objectName: "addMask"
            enabled: root.tool.canAdd || root.canJoin && root.shapesProblem === ""
            iconName: "plus"
            tip: enabled ? qsTr("Add a mask") : root.problem(root.tool.full)
            ToolTip.visible: hovered && !addMenu.visible
            onClicked: addMenu.open()

            AppMenu {
                id: addMenu
                objectName: "addMaskMenu"
                x: addButton.width - width
                y: addButton.height + 6

                MenuNote {
                    visible: root.canJoin
                    width: addMenu.availableWidth
                    topPadding: 6
                    text: qsTr("New mask")
                }
                AppMenuItem {
                    objectName: "addGradient"
                    enabled: root.tool.canAdd
                    iconName: root.kinds[0].icon
                    text: root.kinds[0].label
                    onTriggered: root.tool.add(MaskTool.Kind.Gradient)
                }
                AppMenuItem {
                    objectName: "addCircle"
                    enabled: root.tool.canAdd
                    iconName: root.kinds[1].icon
                    text: root.kinds[1].label
                    onTriggered: root.tool.add(MaskTool.Kind.Circle)
                }
                AppMenuItem {
                    objectName: "addBrush"
                    enabled: root.tool.canAdd
                    iconName: root.kinds[2].icon
                    text: root.kinds[2].label
                    onTriggered: root.tool.beginBrush()
                }
                FoundItem {
                    place: 3
                    full: root.tool.subjectFull
                    visible: root.finds || root.missesSubject
                    enabled: root.finds && full === MaskTool.Full.Nothing
                }
                FoundItem {
                    place: 4
                    full: root.tool.subjectFull
                    visible: root.finds
                }
                MenuNote {
                    objectName: "subjectProblem"
                    width: addMenu.availableWidth
                    leftPadding: 42
                    text: root.whyNot(root.finds, root.missesSubject, root.tool.full, root.tool.subjectFull)
                }
                FoundItem {
                    place: 5
                    full: root.tool.skyFull
                    visible: root.findsSky || root.missesSky
                    enabled: root.findsSky && full === MaskTool.Full.Nothing
                }
                FoundItem {
                    place: 6
                    full: root.tool.skyFull
                    visible: root.findsSky
                }
                MenuNote {
                    objectName: "skyProblem"
                    width: addMenu.availableWidth
                    leftPadding: 42
                    text: root.whyNot(root.findsSky, root.missesSky, root.tool.full, root.tool.skyFull)
                }
                FoundItem {
                    place: 7
                    full: root.tool.personFull
                    visible: root.findsPersons || root.missesPersons
                    enabled: root.findsPersons && full === MaskTool.Full.Nothing
                }
                FoundItem {
                    place: 8
                    full: root.tool.personFull
                    visible: root.findsPersons
                }
                MenuNote {
                    objectName: "personProblem"
                    width: addMenu.availableWidth
                    leftPadding: 42
                    text: root.whyNot(root.findsPersons, root.missesPersons, root.tool.full, root.tool.personFull)
                }
                MenuNote {
                    objectName: "masksProblem"
                    width: addMenu.availableWidth
                    leftPadding: 42
                    text: root.problem(root.tool.full)
                }
                AppMenuSeparator { visible: root.canJoin }
                MenuNote {
                    visible: root.canJoin
                    width: addMenu.availableWidth
                    topPadding: 6
                    text: qsTr("This mask")
                }
                MaskShapeMenu {
                    objectName: "uniteMenu"
                    offered: root.canJoin
                    title: root.joinings[0].label
                    iconName: root.joinings[0].icon
                    tool: root.tool
                    joining: root.joinings[0].value
                    kinds: root.kinds
                    finds: root.finds
                    findsSky: root.findsSky
                    findsPersons: root.findsPersons || root.tool.knowsPerson
                    subjectProblem: root.whyNot(root.finds, false, root.tool.shapesFull, root.tool.subjectShapesFull)
                    skyProblem: root.whyNot(root.findsSky, false, root.tool.shapesFull, root.tool.skyShapesFull)
                    personProblem: root.whyNot(findsPersons, false, root.tool.shapesFull, root.tool.personShapesFull)
                    prefix: "unite"
                }
                MaskShapeMenu {
                    objectName: "subtractMenu"
                    offered: root.canJoin
                    title: root.joinings[1].label
                    iconName: root.joinings[1].icon
                    tool: root.tool
                    joining: root.joinings[1].value
                    kinds: root.kinds
                    finds: root.finds
                    findsSky: root.findsSky
                    findsPersons: root.findsPersons || root.tool.knowsPerson
                    subjectProblem: root.whyNot(root.finds, false, root.tool.shapesFull, root.tool.subjectShapesFull)
                    skyProblem: root.whyNot(root.findsSky, false, root.tool.shapesFull, root.tool.skyShapesFull)
                    personProblem: root.whyNot(findsPersons, false, root.tool.shapesFull, root.tool.personShapesFull)
                    prefix: "subtract"
                }
                MaskShapeMenu {
                    objectName: "withinMenu"
                    offered: root.canJoin
                    title: root.joinings[2].label
                    iconName: root.joinings[2].icon
                    tool: root.tool
                    joining: root.joinings[2].value
                    kinds: root.kinds
                    finds: root.finds
                    findsSky: root.findsSky
                    findsPersons: root.findsPersons || root.tool.knowsPerson
                    subjectProblem: root.whyNot(root.finds, false, root.tool.shapesFull, root.tool.subjectShapesFull)
                    skyProblem: root.whyNot(root.findsSky, false, root.tool.shapesFull, root.tool.skyShapesFull)
                    personProblem: root.whyNot(findsPersons, false, root.tool.shapesFull, root.tool.personShapesFull)
                    prefix: "within"
                }
                MenuNote {
                    objectName: "shapesProblem"
                    visible: root.canJoin && text !== ""
                    width: addMenu.availableWidth
                    leftPadding: 42
                    text: root.shapesProblem
                }
            }
        }
    }
    Note {
        objectName: "noMasks"
        visible: root.tool.names.length === 0 && root.searchText === ""
        text: qsTr("A mask changes light and colour in one part of the photo only. Add one with the plus.")
    }
    ColumnLayout {
        Layout.fillWidth: true
        visible: root.tool.names.length > 0
        spacing: 2

        Repeater {
            model: root.tool.names.length

            ColumnLayout {
                id: entry

                required property int index
                readonly property bool chosen: root.tool.chosen === entry.index

                spacing: 2

                MaskRow {
                    objectName: "mask" + entry.index
                    Layout.fillWidth: true
                    iconName: root.kinds[root.tool.names[entry.index]?.kind ?? 0].icon
                    text: root.maskName(entry.index)
                    chosen: entry.chosen
                    onClicked: root.tool.choose(entry.index)
                }
                Repeater {
                    // Those of the chosen one, where there are several.
                    model: entry.chosen && root.several ? root.tool.shapes.length : 0

                    MaskRow {
                        id: shape

                        required property int index
                        readonly property var facts: root.tool.shapes[shape.index]

                        objectName: "shape" + shape.index
                        Layout.fillWidth: true
                        nested: true
                        iconName: shape.index === 0 ? root.kinds[shape.facts?.kind ?? 0].icon : root.joinings[shape.facts?.joining ?? 0].icon
                        text: root.shapeName(shape.index)
                        note: shape.facts?.around && !root.isNamedAround(shape.facts.kind) ? qsTr("Inverted") : ""
                        chosen: root.tool.shape === shape.index
                        onClicked: root.tool.choose(entry.index, shape.index)
                    }
                }
            }
        }
    }
    RowLayout {
        objectName: "search"
        Layout.fillWidth: true
        visible: root.searchText !== ""
        spacing: 10

        AppBusyIndicator {
            implicitWidth: 18
            implicitHeight: 18
            visible: root.tool.search === MaskTool.Search.Running
            running: visible
        }
        Note {
            objectName: "searchText"
            text: root.searchText
        }
        IconButton {
            objectName: "stopSearch"
            implicitHeight: 32
            text: root.tool.search === MaskTool.Search.Running ? qsTr("Cancel") : qsTr("Close")
            onClicked: root.tool.stopSearch()
        }
    }
    RowLayout {
        Layout.fillWidth: true
        visible: root.has
        spacing: 2

        Item { Layout.fillWidth: true }
        Toggle {
            objectName: "showArea"
            on: root.tool.showsArea
            iconName: "eye"
            tip: qsTr("Show area")
            onClicked: root.tool.showsArea = !root.tool.showsArea
        }
        Toggle {
            objectName: "paint"
            visible: root.tool.kind !== MaskTool.Kind.Brush
            on: root.tool.painting
            iconName: "brush"
            tip: qsTr("Brush (%1)").arg(root.brushKey)
            onClicked: root.tool.painting = !root.tool.painting
        }
        Toggle {
            objectName: "invert"
            on: root.tool.inverted && !root.isNamedAround(root.tool.names[root.tool.chosen]?.kind)
            iconName: "contrast"
            tip: qsTr("Invert the mask")
            onClicked: root.tool.invert()
        }
        Tool {
            id: moreButton
            objectName: "maskMore"
            iconName: "more"
            tip: qsTr("More")
            ToolTip.visible: hovered && !maskMenu.visible
            onClicked: maskMenu.open()

            AppMenu {
                id: maskMenu
                objectName: "maskMenu"
                x: moreButton.width - width
                y: moreButton.height + 6

                // Whether it is about a shape as well, and about one that joins others.
                readonly property bool ofShape: root.several && !root.tool.beginsShape
                readonly property bool further: maskMenu.ofShape && root.tool.shape > 0

                MenuNote {
                    objectName: "shapeTitle"
                    visible: maskMenu.ofShape
                    width: maskMenu.availableWidth
                    topPadding: 6
                    text: root.shapeName(root.tool.shape)
                }
                JoiningItem { place: 0 }
                JoiningItem { place: 1 }
                JoiningItem { place: 2 }
                AppMenuSeparator { visible: maskMenu.further }
                AppMenuItem {
                    objectName: "invertShape"
                    visible: maskMenu.ofShape
                    iconName: "contrast"
                    text: qsTr("Invert the shape")
                    onTriggered: root.tool.invertShape()
                }
                AppMenuItem {
                    objectName: "removeShape"
                    visible: maskMenu.further
                    iconName: "trash"
                    text: qsTr("Delete the shape")
                    hint: root.removeKey
                    onTriggered: root.shapeRemoved()
                }
                AppMenuSeparator { visible: maskMenu.ofShape }
                AppMenuItem {
                    objectName: "duplicateMask"
                    enabled: root.tool.copyFull === MaskTool.Full.Nothing
                    iconName: "copy"
                    text: qsTr("Duplicate the mask")
                    onTriggered: root.tool.duplicate()
                }
                MenuNote {
                    width: maskMenu.availableWidth
                    leftPadding: 42
                    text: root.problem(root.tool.copyFull)
                }
                AppMenuSeparator {}
                AppMenuItem {
                    objectName: "removeMask"
                    iconName: "trash"
                    text: qsTr("Delete the mask")
                    hint: maskMenu.further ? "" : root.removeKey
                    onTriggered: root.removed()
                }
            }
        }
    }

    Note {
        visible: root.tool.begins || root.tool.beginsShape
        text: root.tool.beginsShape ? qsTr("Paint over the part of the photo that the shape is to be.")
                                    : qsTr("Paint over the part of the photo that is to change.")
    }
    ColumnLayout {
        objectName: "brushControls"
        Layout.fillWidth: true
        Layout.bottomMargin: 8
        visible: root.tool.painting
        spacing: root.spacing

        RowLayout {
            // There is nothing to erase before the first stroke.
            visible: root.has && !root.tool.beginsShape
            spacing: 6

            Choice {
                objectName: "paints"
                iconName: "brush"
                text: qsTr("Paint")
                chosen: !root.tool.erasing
                onClicked: root.tool.erasing = false
            }
            Choice {
                objectName: "erases"
                iconName: "eraser"
                text: qsTr("Erase")
                chosen: root.tool.erasing
                onClicked: root.tool.erasing = true
            }
        }
        ValueSlider {
            objectName: "brushSize"
            Layout.fillWidth: true
            label: qsTr("Size")
            value: root.tool.brushSize
            least: 1
            greatest: 100
            neutral: 50
            onMoved: value => root.tool.brushSize = value
        }
        ValueSlider {
            objectName: "brushSoftness"
            Layout.fillWidth: true
            label: qsTr("Soft edge")
            value: root.tool.softness
            least: 0
            greatest: 100
            neutral: 50
            onMoved: value => root.tool.softness = value
        }
        Note {
            objectName: "brushFull"
            visible: !root.tool.takesStroke
            text: qsTr("No further stroke fits: a shape has at most 100, and winding ones take more room.")
            Accessible.role: Accessible.AlertMessage
        }
        Rectangle {
            Layout.fillWidth: true
            Layout.topMargin: 4
            visible: root.has
            implicitHeight: 1
            color: Theme.hairline
        }
    }

    RowLayout {
        Layout.fillWidth: true
        visible: root.has
        spacing: 4

        AppLabel {
            text: qsTr("Brightness range")
            elide: Text.ElideRight
            color: Theme.text
            font.pixelSize: 14
            Accessible.ignored: true

            TapHandler { onDoubleTapped: range.reset() }
        }
        Toggle {
            objectName: "pickTint"
            Layout.preferredHeight: 32
            visible: root.colours
            on: root.tinting
            iconName: "pipette"
            tip: qsTr("Choose a colour in the photo for the mask")
            onClicked: root.tintingToggled()
        }
        Item { Layout.fillWidth: true }
        AppLabel {
            objectName: "rangeText"
            Layout.preferredWidth: 54
            text: Math.round(range.low) + "–" + Math.round(range.high)
            horizontalAlignment: Text.AlignRight
            color: Theme.text
            font.pixelSize: 13
            font.features: { "tnum": 1 }
            Accessible.ignored: true
        }
    }
    AppRangeSlider {
        id: range
        objectName: "brightnessRange"

        readonly property real low: root.tool.low
        readonly property real high: root.tool.high

        // Both at once, since neither goes beyond the other.
        function follow() {
            range.setValues(range.low, range.high)
        }

        function take() {
            root.tool.reshaping = true
            root.tool.setRange(range.first.value, range.second.value)
            if (!range.first.pressed && !range.second.pressed)
                root.tool.release()
        }

        Layout.fillWidth: true
        visible: root.has
        from: 0
        to: 100
        stepSize: 1
        firstName: qsTr("Brightness range, from")
        secondName: qsTr("Brightness range, up to")
        Component.onCompleted: range.follow()
        onLowChanged: range.follow()
        onHighChanged: range.follow()
        onReset: {
            root.tool.setRange(range.from, range.to)
            root.tool.release()
        }
        first.onMoved: range.take()
        second.onMoved: range.take()
        first.onPressedChanged: if (!range.first.pressed) root.tool.release()
        second.onPressedChanged: if (!range.second.pressed) root.tool.release()

        Connections {
            target: root.editor
            function onLeapt() { range.letGo() }
        }
    }
    Sides {
        objectName: "rangeSides"
        visible: root.canJoin && (root.tool.butRange || root.tool.low > 0 || root.tool.high < 100)
        only: qsTr("Only this range")
        others: qsTr("All but this range")
        isBut: root.tool.butRange
        onTurned: isBut => root.tool.butRange = isBut
    }
    ColumnLayout {
        objectName: "tintControls"
        Layout.fillWidth: true
        visible: root.tool.hasColour
        spacing: root.spacing

        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 1
            color: Theme.hairline
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 10

            Rectangle {
                implicitWidth: 20
                implicitHeight: 20
                radius: 10
                color: root.tool.colour
                border.width: 1
                border.color: Theme.outline
            }
            AppLabel {
                Layout.fillWidth: true
                text: qsTr("Colour range")
                elide: Text.ElideRight
                color: Theme.text
                font.pixelSize: 14
            }
            IconButton {
                objectName: "clearTint"
                implicitHeight: 32
                text: qsTr("Remove")
                onClicked: root.tool.clearColour()
            }
        }
        Sides {
            objectName: "tintSides"
            visible: root.joins
            only: qsTr("Only this colour")
            others: qsTr("All but this colour")
            isBut: root.tool.butColour
            onTurned: isBut => root.tool.butColour = isBut
        }
        ValueSlider {
            id: tolerance
            objectName: "tolerance"
            Layout.fillWidth: true
            label: qsTr("Tolerance")
            value: root.tool.tolerance
            least: 0
            greatest: 100
            neutral: root.tool.usualTolerance
            onMoved: value => {
                root.tool.reshaping = true
                root.tool.tolerance = value
            }
            onSettled: root.tool.release()

            Connections {
                target: root.editor
                function onLeapt() { tolerance.letGo() }
            }
        }
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 1
            color: Theme.hairline
        }
    }
    ValueSlider {
        id: feather
        objectName: "feather"
        Layout.fillWidth: true
        visible: root.has && root.tool.kind === MaskTool.Kind.Circle
        label: qsTr("Soft edge")
        value: root.tool.feather
        least: 0
        greatest: 100
        neutral: 50
        onMoved: value => {
            root.tool.reshaping = true
            root.tool.feather = value
        }
        onSettled: root.tool.release()

        Connections {
            target: root.editor
            function onLeapt() { feather.letGo() }
        }
    }
    Repeater {
        model: root.amounts

        AmountSlider {
            required property var modelData
            objectName: "maskAmount" + modelData.value
            Layout.fillWidth: true
            visible: root.has
            editor: root.editor
            mask: root.tool.chosen
            setting: modelData.value
            label: modelData.label
            step: modelData.step ?? 1
            track: modelData.track ?? []
            // Under the red of the area no change could be seen.
            onMoved: root.tool.showsArea = false
        }
    }
}
