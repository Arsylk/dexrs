.class public final Lfx/kotlin/special/Holder$Companion;
.super Ljava/lang/Object;
.source "Special.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/special/Holder;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Companion"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000&\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0002\u0008\u0003\n\u0002\u0010\u0008\n\u0000\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0002\n\u0002\u0018\u0002\n\u0002\u0008\u0004\u0008\u0086\u0003\u0018\u00002\u00020\u0001B\t\u0008\u0002\u00a2\u0006\u0004\u0008\u0002\u0010\u0003J\u0014\u0010\t\u001a\u00020\u00072\u0006\u0010\n\u001a\u00020\u0005H\u0007b\u0002\u0008\u000bR\u000e\u0010\u0004\u001a\u00020\u0005X\u0086T\u00a2\u0006\u0002\n\u0000R\u0015\u0010\u0006\u001a\u00020\u00078\u0006X\u0087\u0004\u0092\u0002\u0002\u0008\u0008\u00a2\u0006\u0002\n\u0000R\u001e\u0010\u000c\u001a\u00020\u00058FX\u0087\u0004r\u0002\u0008\u000b\u00a2\u0006\u000c\u0012\u0004\u0008\r\u0010\u0003\u001a\u0004\u0008\u000e\u0010\u000f"
    }
    d2 = {
        "Lfx/kotlin/special/Holder$Companion;",
        "",
        "<init>",
        "()V",
        "MAX",
        "",
        "EMPTY",
        "Lfx/kotlin/special/Holder;",
        "Lkotlin/jvm/JvmField;",
        "of",
        "id",
        "Lkotlin/jvm/JvmStatic;",
        "count",
        "getCount$annotations",
        "getCount",
        "()I"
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

    .line 49
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public synthetic constructor <init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V
    .registers 2

    invoke-direct {p0}, Lfx/kotlin/special/Holder$Companion;-><init>()V

    return-void
.end method

.method public static synthetic getCount$annotations()V
    .registers 0
    .annotation runtime Lkotlin/jvm/JvmStatic;
    .end annotation

    return-void
.end method


# virtual methods
.method public final getCount()I
    .registers 2

    .line 56
    const/4 v0, 0x1

    return v0
.end method

.method public final of(I)Lfx/kotlin/special/Holder;
    .registers 4
    .param p1, "id"    # I
    .annotation runtime Lkotlin/jvm/JvmStatic;
    .end annotation

    .line 54
    new-instance v0, Lfx/kotlin/special/Holder;

    const/16 v1, 0x64

    invoke-static {p1, v1}, Lkotlin/ranges/RangesKt;->coerceAtMost(II)I

    move-result v1

    invoke-direct {v0, v1}, Lfx/kotlin/special/Holder;-><init>(I)V

    return-object v0
.end method
