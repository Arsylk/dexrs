.class public final Lfx/kotlin/objects/Holder;
.super Ljava/lang/Object;
.source "Objects.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/objects/Holder$Companion;
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u000c\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0002\u0008\u0003\u0018\u0000 \u00042\u00020\u0001:\u0001\u0004B\u0007\u00a2\u0006\u0004\u0008\u0002\u0010\u0003"
    }
    d2 = {
        "Lfx/kotlin/objects/Holder;",
        "",
        "<init>",
        "()V",
        "Companion"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation


# static fields
.field public static final Companion:Lfx/kotlin/objects/Holder$Companion;

.field private static initialised:Z

.field private static final names:Ljava/util/List;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Ljava/util/List<",
            "Ljava/lang/String;",
            ">;"
        }
    .end annotation
.end field


# direct methods
.method static constructor <clinit>()V
    .registers 2

    new-instance v0, Lfx/kotlin/objects/Holder$Companion;

    const/4 v1, 0x0

    invoke-direct {v0, v1}, Lfx/kotlin/objects/Holder$Companion;-><init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V

    sput-object v0, Lfx/kotlin/objects/Holder;->Companion:Lfx/kotlin/objects/Holder$Companion;

    .line 129
    nop

    .line 130
    const-string v0, "x"

    const-string v1, "y"

    filled-new-array {v0, v1}, [Ljava/lang/String;

    move-result-object v0

    invoke-static {v0}, Lkotlin/collections/CollectionsKt;->listOf([Ljava/lang/Object;)Ljava/util/List;

    move-result-object v0

    sput-object v0, Lfx/kotlin/objects/Holder;->names:Ljava/util/List;

    .line 131
    const/4 v0, 0x1

    sput-boolean v0, Lfx/kotlin/objects/Holder;->initialised:Z

    .line 132
    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 124
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static final synthetic access$getInitialised$cp()Z
    .registers 1

    .line 124
    sget-boolean v0, Lfx/kotlin/objects/Holder;->initialised:Z

    return v0
.end method

.method public static final synthetic access$getNames$cp()Ljava/util/List;
    .registers 1

    .line 124
    sget-object v0, Lfx/kotlin/objects/Holder;->names:Ljava/util/List;

    return-object v0
.end method

.method public static final synthetic access$setInitialised$cp(Z)V
    .registers 1
    .param p0, "<set-?>"    # Z

    .line 124
    sput-boolean p0, Lfx/kotlin/objects/Holder;->initialised:Z

    return-void
.end method
