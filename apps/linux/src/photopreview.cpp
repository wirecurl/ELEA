#include "photopreview.h"

#include "darkroom.h"

#include <QOpenGLContext>
#include <QQuickWindow>
#include <QSGGeometryNode>
#include <QSGImageNode>
#include <QSGMaterial>
#include <QSGRendererInterface>
#include <QSGTexture>

#include <array>
#include <cstring>

using namespace Qt::StringLiterals;

namespace {

// In the order of their bindings in develop.frag, which begin with 1.
enum Picture { Photo, Table, LightMap, Areas, Fine, PictureCount };

// Ends of the uniform buffer in the shaders.
constexpr int kMatrixSize = 64;
constexpr int kUniformSize = 112;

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
        // Three numbers take the place of four.
        const std::array numbers{state.opacity(), material->tableSize, material->evenLight, material->exposure,
                                 texture, clarity, dehaze, 0.0f, red, green, blue, lost};
        static_assert(kMatrixSize + sizeof(numbers) == kUniformSize);
        std::memcpy(buffer + kMatrixSize, numbers.data(), sizeof(numbers));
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

    void show(const std::shared_ptr<const DevelopedPhoto> &photo, const QRectF &rect, bool mirror)
    {
        const bool changed = photo != m_shown;
        const bool drawn = !photo->drawn.isNull();
        if (changed && m_shown && drawn != !m_shown->drawn.isNull())
            clear();
        const QRectF part = mirror ? QRectF(1, 0, -1, 1) : QRectF(0, 0, 1, 1);
        if (drawn)
            showDrawn(*photo, rect, mirror, changed);
        else
            develop(*photo, rect, part, changed);
        m_shown = photo;
    }

private:
    void clear()
    {
        removeAllChildNodes();
        m_developed.reset();
        m_image.reset();
    }

    void showDrawn(const DevelopedPhoto &photo, const QRectF &rect, bool mirror, bool changed)
    {
        if (!m_image) {
            m_image.reset(m_window->createImageNode());
            m_image->setFlag(QSGNode::OwnedByParent, false);
            m_image->setOwnsTexture(true);
            m_image->setFiltering(QSGTexture::Linear);
            changed = true;
        }
        if (changed)
            m_image->setTexture(m_window->createTextureFromImage(photo.drawn, QQuickWindow::TextureIsOpaque));
        m_image->setTextureCoordinatesTransform(mirror ? QSGImageNode::MirrorHorizontally
                                                       : QSGImageNode::NoTransform);
        m_image->setRect(rect);
        if (!m_image->parent())
            appendChildNode(m_image.get());
    }

    void develop(const DevelopedPhoto &photo, const QRectF &rect, const QRectF &part, bool changed)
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
            // The photo is the same until another one is opened, whatever wraps it.
            if (!m_shown || !material->textures[Photo] || m_shown->photo.constBits() != photo.photo.constBits())
                bring(Photo, photo.photo);
            bring(Table, photo.table);
            // Every binding needs a texture, also one that is not looked at.
            bring(LightMap, photo.lightMap.isNull() ? photo.table : photo.lightMap);
            bring(Areas, photo.areas.isNull() ? photo.table : photo.areas);
            bring(Fine, photo.fine.isNull() ? photo.table : photo.fine);
            material->tableSize = float(photo.tableSize);
            material->evenLight = photo.evenLight;
            material->detail = photo.detail;
            material->haze = photo.haze;
            material->exposure = photo.exposure;
            m_developed->markDirty(QSGNode::DirtyMaterial);
        }
        QSGGeometry::updateTexturedRectGeometry(m_developed->geometry(), rect, part);
        m_developed->markDirty(QSGNode::DirtyGeometry);
        if (!m_developed->parent())
            appendChildNode(m_developed.get());
    }

    QQuickWindow *m_window;
    std::shared_ptr<const DevelopedPhoto> m_shown;
    std::unique_ptr<QSGGeometryNode> m_developed;
    std::unique_ptr<QSGImageNode> m_image;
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

bool PhotoPreview::isMirror() const
{
    return m_mirror;
}

void PhotoPreview::setMirror(bool mirror)
{
    if (m_mirror == mirror)
        return;
    m_mirror = mirror;
    update();
    emit mirrorChanged();
}

bool PhotoPreview::isReady() const
{
    return m_editor && m_editor->darkroom()->photo();
}

QSize PhotoPreview::pixels() const
{
    if (!isReady())
        return {};
    const auto photo = m_editor->darkroom()->photo();
    return photo->drawn.isNull() ? photo->photo.size() : photo->drawn.size();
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
    node->show(photo, boundingRect(), m_mirror);
    return node;
}
