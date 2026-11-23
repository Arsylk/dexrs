.class public final Lfx/kotlin/objects/Counter$Companion;
.super Ljava/lang/Object;
.source "Objects.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/objects/Counter;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Companion"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u00004\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0002\u0008\u0003\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010\u000e\n\u0002\u0008\u0005\n\u0002\u0010!\n\u0002\u0008\u0003\n\u0002\u0018\u0002\n\u0000\n\u0002\u0018\u0002\n\u0002\u0008\u0004\n\u0002\u0010\u0002\u0008\u0086\u0003\u0018\u00002\u00020\u0001B\t\u0008\u0002\u00a2\u0006\u0004\u0008\u0002\u0010\u0003J\u0014\u0010\u0010\u001a\u00020\u00112\u0006\u0010\u0012\u001a\u00020\u0005H\u0007b\u0002\u0008\u0013J\u0006\u0010\u0017\u001a\u00020\u0018R\u000e\u0010\u0004\u001a\u00020\u0005X\u0086T\u00a2\u0006\u0002\n\u0000R\u000e\u0010\u0006\u001a\u00020\u0007X\u0086T\u00a2\u0006\u0002\n\u0000R\u001e\u0010\t\u001a\u00020\u00052\u0006\u0010\u0008\u001a\u00020\u0005@BX\u0086\u000e\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\n\u0010\u000bR\u0017\u0010\u000c\u001a\u0008\u0012\u0004\u0012\u00020\u00050\r\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u000e\u0010\u000fR\u001e\u0010\u0014\u001a\u00020\u00058FX\u0087\u0004r\u0002\u0008\u0013\u00a2\u0006\u000c\u0012\u0004\u0008\u0015\u0010\u0003\u001a\u0004\u0008\u0016\u0010\u000b"
    }
    d2 = {
        "Lfx/kotlin/objects/Counter$Companion;",
        "",
        "<init>",
        "()V",
        "STEP",
        "",
        "LABEL",
        "",
        "value",
        "total",
        "getTotal",
        "()I",
        "created",
        "",
        "getCreated",
        "()Ljava/util/List;",
        "of",
        "Lfx/kotlin/objects/Counter;",
        "start",
        "Lkotlin/jvm/JvmStatic;",
        "doubled",
        "getDoubled$annotations",
        "getDoubled",
        "reset",
        ""
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# direct methods
.method private constructor <init>()V
    .registers 1

    .line 47
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public synthetic constructor <init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V
    .registers 2

    invoke-direct {p0}, Lfx/kotlin/objects/Counter$Companion;-><init>()V

    return-void
.end method

.method public static synthetic getDoubled$annotations()V
    .registers 0
    .annotation runtime Lkotlin/jvm/JvmStatic;
    .end annotation

    return-void
.end method


# virtual methods
.method public final getCreated()Ljava/util/List;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/util/List<",
            "Ljava/lang/Integer;",
            ">;"
        }
    .end annotation

    .line 56
    # getter for: Lfx/kotlin/objects/Counter;->created:Ljava/util/List;
    invoke-static {}, Lfx/kotlin/objects/Counter;->access$getCreated$cp()Ljava/util/List;

    move-result-object v0

    return-object v0
.end method

.method public final getDoubled()I
    .registers 2

    .line 66
    invoke-virtual {p0}, Lfx/kotlin/objects/Counter$Companion;->getTotal()I

    move-result v0

    mul-int/lit8 v0, v0, 0x2

    return v0
.end method

.method public final getTotal()I
    .registers 2

    .line 52
    # getter for: Lfx/kotlin/objects/Counter;->total:I
    invoke-static {}, Lfx/kotlin/objects/Counter;->access$getTotal$cp()I

    move-result v0

    return v0
.end method

.method public final of(I)Lfx/kotlin/objects/Counter;
    .registers 4
    .param p1, "start"    # I
    .annotation runtime Lkotlin/jvm/JvmStatic;
    .end annotation

    .line 60
    invoke-virtual {p0}, Lfx/kotlin/objects/Counter$Companion;->getCreated()Ljava/util/List;

    move-result-object v0

    invoke-static {p1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v1

    invoke-interface {v0, v1}, Ljava/util/List;->add(Ljava/lang/Object;)Z

    .line 61
    new-instance v0, Lfx/kotlin/objects/Counter;

    const/4 v1, 0x0

    invoke-direct {v0, p1, v1}, Lfx/kotlin/objects/Counter;-><init>(ILkotlin/jvm/internal/DefaultConstructorMarker;)V

    return-object v0
.end method

.method public final reset()V
    .registers 2

    .line 69
    const/4 v0, 0x0

    invoke-static {v0}, Lfx/kotlin/objects/Counter;->access$setTotal$cp(I)V

    .line 70
    invoke-virtual {p0}, Lfx/kotlin/objects/Counter$Companion;->getCreated()Ljava/util/List;

    move-result-object v0

    invoke-interface {v0}, Ljava/util/List;->clear()V

    .line 71
    return-void
.end method
