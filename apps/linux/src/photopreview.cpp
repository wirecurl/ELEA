#include "photopreview.h"

#include "darkroom.h"

#include <QOpenGLContext>
#include <QQuickWindow>
#include <QSGGeometryNode>
#include <QSGImageNode>
#include <QSGMaterial>
#include <QSGRendererInterface>
#include <QSGTexture>

#include <algorithm>
#include <array>
#include <cstring>
#include <utility>

using namespace Qt::StringLiterals;

namespace {

// In the order of their bindings in develop.frag, which begin with 1.
enum Picture { Photo, Tables, LightMap, Areas, Fine, Brightness, Coverage, Tints, Codes, Relights, Subjects, PictureCount };

// Ends of the uniform buffer in the shaders.
constexpr int kMatrixSize = 64;
constexpr int kUniformSize = 656;
// As many masks as the shader has room for: a channel of a texel for each.
constexpr size_t kChannels = 4;
constexpr size_t kMostMasks = 8;
// What takes a colour to where those of a range are.
constexpr size_t kTintNumbers = 6;

const QImage &nothing()
{
    static const QImage pixel = [] {
        QImage image(1, 1, QImage::Format_RGBA8888_Premultiplied);
        image.fill(Qt::transparent);
        return image;
    }();
    return pixel;
}

class DevelopMaterial final : public QSGMaterial
{
public:
    QSGMaterialType *type() const override
    {
        static QSGMaterialType type;
        return &type;
    }
    QSGMaterialShader *createShader(QSGRendererInterface::RenderMode) const override;
    int compare(const QSGMaterial *) const override
    {
        // One photo is edited at a time, so nothing is gained by drawing two at once.
        return 1;
    }

    std::array<std::unique_ptr<QSGTexture>, PictureCount> textures;
    float tableSize = 0;
    float evenLight = 0;
    float exposure = 0;
    std::array<float, 3> detail{};
    std::array<float, 4> haze{};
    std::array<float, 3> luminance{};
    bool isWide = false;
    float planes = 0;
    std::array<float, kMostMasks> low{};
    std::array<float, kMostMasks> high{};
    // 1 for a range that leaves everything but what it tells.
    std::array<float, kMostMasks> invertedRanges{};
    std::array<float, kMostMasks> invertedTints{};
    // Four for each.
    std::array<float, kMostMasks * 4> more{};
    // For every four masks the first number of each, then the second.
    std::array<float, kMostMasks * kTintNumbers> tinted{};
    bool isLit = false;
    float relightSize = 0;
    // That of the photo and then of each mask, from 1 on or 0 for none.
    float relight = 0;
    std::array<float, kMostMasks> maskRelights{};
    int subjectCount = 0;
    // 1 for each mask that is of the second subject.
    std::array<float, kMostMasks> ofSecond{};
};

class DevelopShader final : public QSGMaterialShader
{
public:
    DevelopShader()
    {
        setShaderFileName(VertexStage, u":/shaders/develop.vert.qsb"_s);
        setShaderFileName(FragmentStage, u":/shaders/develop.frag.qsb"_s);
    }

    bool updateUniformData(RenderState &state, QSGMaterial *newMaterial, QSGMaterial *) override
    {
        const auto *material = static_cast<DevelopMaterial *>(newMaterial);
        char *buffer = state.uniformData()->data();
        const QMatrix4x4 matrix = state.combinedMatrix();
        std::memcpy(buffer, matrix.constData(), kMatrixSize);
        const auto &[texture, clarity, dehaze] = material->detail;
        const auto &[red, green, blue, lost] = material->haze;
        const auto &[redLight, greenLight, blueLight] = material->luminance;
        const std::array numbers{state.opacity(), material->tableSize, material->evenLight, material->exposure,
                                 texture, clarity, dehaze, material->planes, red, green, blue, lost,
                                 redLight, greenLight, blueLight, material->isWide ? 1.0f : 0.0f};
        const std::array sensed{material->isLit ? 1.0f : 0.0f, material->relightSize, material->relight,
                                float(material->subjectCount)};
        static_assert(kMatrixSize + sizeof(numbers) + sizeof(material->low) + sizeof(material->high)
                          + sizeof(material->invertedRanges) + sizeof(material->invertedTints)
                          + sizeof(material->more) + sizeof(material->tinted) + sizeof(sensed)
                          + sizeof(material->maskRelights) + sizeof(material->ofSecond)
                      == kUniformSize);
        buffer += kMatrixSize;
        const auto write = [&buffer](const auto &values) {
            std::memcpy(buffer, values.data(), sizeof(values));
            buffer += sizeof(values);
        };
        write(numbers);
        write(material->low);
        write(material->high);
        write(material->invertedRanges);
        write(material->invertedTints);
        write(material->more);
        write(material->tinted);
        write(sensed);
        write(material->maskRelights);
        write(material->ofSecond);
        return true;
    }

    void updateSampledImage(RenderState &state, int binding, QSGTexture **texture, QSGMaterial *newMaterial,
                            QSGMaterial *) override
    {
        const auto *material = static_cast<DevelopMaterial *>(newMaterial);
        *texture = material->textures[size_t(binding - 1)].get();
        (*texture)->commitTextureOperations(state.rhi(), state.resourceUpdateBatch());
    }
};

QSGMaterialShader *DevelopMaterial::createShader(QSGRendererInterface::RenderMode) const
{
    return new DevelopShader;
}

class PreviewNode final : public QSGNode
{
public:
    explicit PreviewNode(QQuickWindow *window)
        : m_window(window)
    {
    }

    void show(const std::shared_ptr<const DevelopedPhoto> &photo, const QRectF &rect, bool uncoloured)
    {
        const QImage &image = uncoloured ? photo->healed : photo->drawn;
        if (image.isNull()) {
            m_image.reset();
            develop(*photo, rect, photo != m_shown);
            m_shown = photo;
            return;
        }
        // Kept, so that the photo need not be brought again.
        if (m_developed && m_developed->parent())
            removeChildNode(m_developed.get());
        showImage(image, rect);
    }

private:
    void showImage(const QImage &image, const QRectF &rect)
    {
        if (!m_image) {
            m_image.reset(m_window->createImageNode());
            m_image->setFlag(QSGNode::OwnedByParent, false);
            m_image->setOwnsTexture(true);
            m_image->setFiltering(QSGTexture::Linear);
            m_pixels = nullptr;
        }
        if (std::exchange(m_pixels, image.constBits()) != image.constBits())
            m_image->setTexture(m_window->createTextureFromImage(image, QQuickWindow::TextureIsOpaque));
        m_image->setRect(rect);
        if (!m_image->parent())
            appendChildNode(m_image.get());
    }

    void develop(const DevelopedPhoto &photo, const QRectF &rect, bool changed)
    {
        if (!m_developed) {
            m_developed = std::make_unique<QSGGeometryNode>();
            m_developed->setFlag(QSGNode::OwnedByParent, false);
            m_developed->setGeometry(new QSGGeometry(QSGGeometry::defaultAttributes_TexturedPoint2D(), 4));
            m_developed->setMaterial(new DevelopMaterial);
            m_developed->setFlags(QSGNode::OwnsGeometry | QSGNode::OwnsMaterial);
            changed = true;
        }
        auto *material = static_cast<DevelopMaterial *>(m_developed->material());
        if (changed) {
            const auto bring = [&](Picture picture, const QImage &image) {
                std::unique_ptr<QSGTexture> &texture = material->textures[picture];
                if (texture && m_brought[picture] == image.cacheKey())
                    return;
                texture.reset(m_window->createTextureFromImage(image));
                texture->setFiltering(QSGTexture::Nearest);
                m_brought[picture] = image.cacheKey();
            };
            // The photo is often the same, whatever wraps it.
            if (!m_shown || !material->textures[Photo] || m_shown->photo.constBits() != photo.photo.constBits())
                bring(Photo, photo.photo);
            bring(Tables, photo.tables);
            // Every binding needs a texture, also one that is not looked at: always the same, which is brought once.
            bring(LightMap, photo.lightMap.isNull() ? nothing() : photo.lightMap);
            bring(Areas, photo.areas.isNull() ? nothing() : photo.areas);
            bring(Fine, photo.fine.isNull() ? nothing() : photo.fine);
            bring(Brightness, photo.brightness.isNull() ? nothing() : photo.brightness);
            bring(Tints, photo.tints.isNull() ? nothing() : photo.tints);
            bring(Coverage, photo.coverage.isNull() ? nothing() : photo.coverage);
            bring(Subjects, photo.subjects.isNull() ? nothing() : photo.subjects);
            material->subjectCount = photo.subjectCount;
            // As with the photo.
            if (photo.codes.isNull() || !m_shown || !material->textures[Codes]
                || m_shown->codes.constBits() != photo.codes.constBits())
                bring(Codes, photo.codes.isNull() ? nothing() : photo.codes);
            bring(Relights, photo.relights.isNull() ? nothing() : photo.relights);
            material->isLit = !photo.codes.isNull();
            material->relightSize = float(photo.relightSize);
            material->tableSize = float(photo.tableSize);
            material->evenLight = photo.evenLight;
            material->detail = photo.detail;
            material->haze = photo.haze;
            material->exposure = photo.exposure;
            material->luminance = photo.luminance;
            material->isWide = photo.isWide;
            const size_t masks = std::min(photo.maskRanges.size() / 2, kMostMasks);
            material->planes = float((masks + kChannels - 1) / kChannels);
            for (size_t mask = 0; mask < masks; ++mask) {
                material->low[mask] = photo.maskRanges[2 * mask];
                material->high[mask] = photo.maskRanges[2 * mask + 1];
                material->invertedRanges[mask] = photo.maskInversions[2 * mask];
                material->invertedTints[mask] = photo.maskInversions[2 * mask + 1];
                material->ofSecond[mask] = photo.maskSubjects[mask];
                const size_t first = mask / kChannels * kChannels * kTintNumbers + mask % kChannels;
                for (size_t number = 0; number < kTintNumbers; ++number)
                    material->tinted[first + kChannels * number] = photo.maskTints[kTintNumbers * mask + number];
            }
            std::copy_n(photo.maskAmounts.begin(), std::min(photo.maskAmounts.size(), material->more.size()),
                        material->more.begin());
            const auto relight = [&photo](size_t place) {
                return place < photo.relightPlaces.size() ? photo.relightPlaces[place] : 0.0f;
            };
            material->relight = relight(0);
            for (size_t mask = 0; mask < kMostMasks; ++mask)
                material->maskRelights[mask] = relight(mask + 1);
            m_developed->markDirty(QSGNode::DirtyMaterial);
        }
        QSGGeometry::updateTexturedRectGeometry(m_developed->geometry(), rect, QRectF(0, 0, 1, 1));
        m_developed->markDirty(QSGNode::DirtyGeometry);
        if (!m_developed->parent())
            appendChildNode(m_developed.get());
    }

    QQuickWindow *m_window;
    std::shared_ptr<const DevelopedPhoto> m_shown;
    std::unique_ptr<QSGGeometryNode> m_developed;
    std::unique_ptr<QSGImageNode> m_image;
    // Of the picture in it.
    const uchar *m_pixels = nullptr;
    std::array<qint64, PictureCount> m_brought{};
};

} // namespace

PhotoPreview::PhotoPreview(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
}

PhotoEditor *PhotoPreview::editor() const
{
    return m_editor;
}

void PhotoPreview::setEditor(PhotoEditor *editor)
{
    if (m_editor == editor)
        return;
    if (m_editor)
        m_editor->darkroom()->disconnect(this);
    m_editor = editor;
    if (m_editor) {
        connect(m_editor->darkroom(), &Darkroom::developed, this, [this] {
            update();
            emit developed();
        });
    }
    findOutWhatDraws();
    update();
    emit editorChanged();
    emit developed();
}

bool PhotoPreview::isReady() const
{
    return m_editor && m_editor->darkroom()->photo();
}

QSize PhotoPreview::pixels() const
{
    if (!isReady())
        return {};
    return m_editor->darkroom()->photo()->photo.size();
}

bool PhotoPreview::isUncoloured() const
{
    return m_uncoloured;
}

void PhotoPreview::setUncoloured(bool uncoloured)
{
    if (m_uncoloured == uncoloured)
        return;
    m_uncoloured = uncoloured;
    update();
    emit uncolouredChanged();
}

void PhotoPreview::itemChange(ItemChange change, const ItemChangeData &value)
{
    if (change == ItemSceneChange) {
        disconnect(m_started);
        if (value.window) {
            m_started = connect(value.window, &QQuickWindow::sceneGraphInitialized, this,
                                &PhotoPreview::findOutWhatDraws, Qt::QueuedConnection);
        }
        findOutWhatDraws();
    }
    QQuickItem::itemChange(change, value);
}

void PhotoPreview::findOutWhatDraws()
{
    if (!m_editor || !window() || !window()->isSceneGraphInitialized())
        return;
    const QSGRendererInterface *renderer = window()->rendererInterface();
    bool canDevelop = QSGRendererInterface::isApiRhiBased(renderer->graphicsApi());
    if (renderer->graphicsApi() == QSGRendererInterface::OpenGL) {
        // Before 3 it has neither numbers in textures nor whole ones in shaders.
        const auto *context = static_cast<QOpenGLContext *>(
            renderer->getResource(window(), QSGRendererInterface::OpenGLContextResource));
        canDevelop = context && context->format().majorVersion() >= 3;
    }
    m_editor->darkroom()->setDrawing(!canDevelop);
}

QSGNode *PhotoPreview::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *)
{
    auto *node = static_cast<PreviewNode *>(oldNode);
    const auto photo = m_editor ? m_editor->darkroom()->photo() : nullptr;
    // One made for the other way of drawing is on its way already.
    const bool software = window()->rendererInterface()->graphicsApi() == QSGRendererInterface::Software;
    if (!photo || size().isEmpty() || (software && photo->drawn.isNull())) {
        delete node;
        return nullptr;
    }
    if (!node)
        node = new PreviewNode(window());
    node->show(photo, boundingRect(), m_uncoloured);
    return node;
}
