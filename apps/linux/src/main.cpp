#include "foreigntext.h"
#include "imageprovider.h"
#include "photolibrary.h"
#include "typeface.h"

#include <QCommandLineParser>
#include <QDir>
#include <QGuiApplication>
#include <QImageReader>
#include <QLibraryInfo>
#include <QPointer>
#include <QQmlApplicationEngine>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QStandardPaths>
#include <QTextStream>
#include <QTimer>
#include <QTranslator>
#include <QtQml/QQmlExtensionPlugin>

#include <cstdio>
#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

// The only place in the app that names it.
constexpr auto kDisplayName = "Elea";

struct BenchPhase
{
    const char *name;
    int zoomSteps;  // applied when the phase starts
    qreal velocity; // fling speed in px/s, renewed every 250 ms; 0 zooms back and forth instead
    bool picked = false; // with every photo picked
};

void runBenchmark(QQuickWindow *window)
{
    // Goes with the views when the server signs the account out meanwhile.
    const QPointer<QObject> timeline = window ? window->findChild<QObject *>(u"timeline"_s) : nullptr;
    static const std::vector<BenchPhase> phases{{"scroll, 8 columns", 0, 9000},
                                                {"scroll, 18 columns", 2, 16000},
                                                {"scroll, 44 columns", 2, 30000},
                                                {"zoom morphs", -2, 0},
                                                {"picked, 18 columns", 0, 16000, true}};
    auto phase = std::make_shared<size_t>(0);
    auto ticks = std::make_shared<int>(0);
    auto *timer = new QTimer(window);
    timer->setInterval(250);
    QObject::connect(timer, &QTimer::timeout, window, [=] {
        if (!timeline) {
            std::fprintf(stderr, "There is no timeline to measure any more; the server may have signed the account out.\n");
            timer->stop();
            QCoreApplication::exit(1);
            return;
        }
        const BenchPhase &current = phases[*phase];
        if (*ticks == 0) {
            if (current.picked) {
                if (auto *selection = timeline->property("selection").value<QObject *>())
                    QMetaObject::invokeMethod(selection, "selectAll");
            }
            QMetaObject::invokeMethod(timeline, "zoom", current.zoomSteps);
            QMetaObject::invokeMethod(timeline, "resetStats");
        }
        if (current.velocity > 0)
            QMetaObject::invokeMethod(timeline, "fling", current.velocity * ((*ticks / 8) % 2 ? -1 : 1));
        else if (*ticks % 2 == 0)
            QMetaObject::invokeMethod(timeline, "zoom", (*ticks / 2) % 2 ? -1 : 1);
        if (++*ticks < 24)
            return;

        QVariantMap stats;
        QMetaObject::invokeMethod(timeline, "stats", qReturnArg(stats));
        std::fprintf(stderr, "%-20s %6.1f fps   p99 %5.2f ms   worst %6.2f ms   %5d tiles   %6llu decoded\n",
                     current.name, stats.value(u"fps"_s).toDouble(), stats.value(u"p99"_s).toDouble(),
                     stats.value(u"worst"_s).toDouble(), stats.value(u"tiles"_s).toInt(),
                     stats.value(u"decoded"_s).toULongLong());
        *ticks = 0;
        if (++*phase == phases.size()) {
            timer->stop();
            QCoreApplication::quit();
        }
    });
    QTimer::singleShot(1500, timer, qOverload<>(&QTimer::start));
}

// Waits for thumbnails to arrive before saving the window, for screenshots in docs and reviews.
void grabWhenSettled(QQuickWindow *window, const QString &file)
{
    QTimer::singleShot(4000, window, [window, file] {
        if (!window->grabWindow().save(file))
            std::fprintf(stderr, "Could not save %s\n", qPrintable(file));
        QCoreApplication::quit();
    });
}

// Signs in without a window, to an Elea server with `user`, else to Immich. The password or the API key is read from
// standard input, so it never shows up in the process list or the shell history.
int signInFromTerminal(PhotoLibrary &library, const QString &server, const QString &user, bool readOnly)
{
    std::fprintf(stderr, user.isEmpty() ? "API key: " : "Password: ");
    const QString secret = QTextStream(stdin).readLine();
    int status = 1;
    QObject::connect(&library, &PhotoLibrary::signInSucceeded, &library, [&] {
        std::fprintf(stderr, "Signed in as %s on %s%s\n", qPrintable(library.userName()), qPrintable(library.server()),
                     library.readOnly() ? " (read-only)" : "");
        status = 0;
        QCoreApplication::quit();
    });
    QObject::connect(&library, &PhotoLibrary::signInFailed, &library,
                     [](PhotoLibrary::Problem problem, const QString &details) {
                         std::fprintf(stderr, "%s\n%s\n", qPrintable(PhotoLibrary::describe(problem)),
                                      qPrintable(details));
                         QCoreApplication::quit();
                     });
    if (user.isEmpty())
        library.signIn(server, secret, readOnly);
    else
        library.signInElea(server, user, secret);
    QCoreApplication::exec();
    return status;
}

} // namespace

int main(int argc, char *argv[])
{
    // Room for thousands of small thumbnails in one texture, so dense zoom levels batch into a few draws.
    if (!qEnvironmentVariableIsSet("QSG_ATLAS_WIDTH")) {
        qputenv("QSG_ATLAS_WIDTH", "4096");
        qputenv("QSG_ATLAS_HEIGHT", "4096");
    }
    QGuiApplication app(argc, argv);
    QGuiApplication::setApplicationName(u"elea"_s);
    QGuiApplication::setApplicationDisplayName(QString::fromLatin1(kDisplayName));
    QGuiApplication::setApplicationVersion(QStringLiteral(ELEA_VERSION));
    QGuiApplication::setDesktopFileName(u"elea"_s);

    QTranslator qtTranslator;
    if (qtTranslator.load(QLocale(), u"qt"_s, u"_"_s, QLibraryInfo::path(QLibraryInfo::TranslationsPath)))
        QCoreApplication::installTranslator(&qtTranslator);
    QTranslator translator;
    if (translator.load(QLocale(), u"elea"_s, u"_"_s, u":/i18n"_s))
        QCoreApplication::installTranslator(&translator);
    // In megabytes: Qt opens photos of up to 64 megapixels, and cameras take larger ones.
    QImageReader::setAllocationLimit(512);

    QCommandLineParser parser;
    parser.setApplicationDescription(QCoreApplication::translate("main", "A photo library for the desktop, for a %1 or an Immich server.").arg(QString::fromLatin1(kDisplayName)));
    parser.addHelpOption();
    parser.addVersionOption();
    const QCommandLineOption signInOption(u"sign-in"_s,
                                          QCoreApplication::translate("main", "Sign in to the Immich server <server>, reading the API key from standard input; with --user, to a %1 server.").arg(QString::fromLatin1(kDisplayName)),
                                          u"server"_s);
    const QCommandLineOption userOption(u"user"_s,
                                        QCoreApplication::translate("main", "With --sign-in: sign in to a %1 server as <username>, reading the password from standard input.").arg(QString::fromLatin1(kDisplayName)),
                                        u"username"_s);
    const QCommandLineOption readWriteOption(u"allow-changes"_s,
                                             QCoreApplication::translate("main", "With --sign-in to Immich: allow changes on the server. Without it the account is read-only."));
    const QCommandLineOption benchOption(u"bench"_s,
                                         QCoreApplication::translate("main", "Fling through the library at several zoom levels, print frame times and quit."));
    const QCommandLineOption grabOption(u"grab"_s,
                                        QCoreApplication::translate("main", "Save a screenshot of the window to <file> once the library has loaded, and quit."),
                                        u"file"_s);
    parser.addOptions({signInOption, userOption, readWriteOption, benchOption, grabOption});
    parser.process(app);

    std::unique_ptr<PhotoLibrary> library;
    try {
        library = std::make_unique<PhotoLibrary>(QStandardPaths::writableLocation(QStandardPaths::AppDataLocation),
                                                 QStandardPaths::writableLocation(QStandardPaths::CacheLocation));
    } catch (const rust::Error &error) {
        std::fprintf(stderr, "The library could not be opened: %s\n", error.what());
        return 1;
    }
    if (parser.isSet(signInOption))
        return signInFromTerminal(*library, parser.value(signInOption), parser.value(userOption),
                                  !parser.isSet(readWriteOption));
    if (parser.isSet(benchOption) && (!library->signedIn() || library->expired())) {
        std::fprintf(stderr, "Nobody is signed in; --bench measures the timeline of an account. Sign in first.\n");
        return 1;
    }
    PhotoLibrary::setInstance(library.get());

    useTypeface(u":/qt/qml/Elea/fonts"_s);
    QQuickStyle::setStyle(u"Basic"_s);
    QQmlApplicationEngine engine;
    guardAgainstForeignText(engine);
    engine.addImageProvider(u"asset"_s, new AssetImageProvider(*library));
    QObject::connect(&engine, &QQmlApplicationEngine::objectCreationFailed, &app,
                     [] { QCoreApplication::exit(1); }, Qt::QueuedConnection);
    engine.loadFromModule("Elea", "Main");
    if (library->signedIn())
        library->refresh();
    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().value(0));
    if (parser.isSet(benchOption))
        runBenchmark(window);
    else if (parser.isSet(grabOption) && window)
        grabWhenSettled(window, parser.value(grabOption));
    return QGuiApplication::exec();
}
