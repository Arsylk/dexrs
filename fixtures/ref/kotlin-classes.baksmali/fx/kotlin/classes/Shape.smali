.class public abstract Lfx/kotlin/classes/Shape;
.super Ljava/lang/Object;
.source "Classes.kt"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/kotlin/classes/Shape$Circle;,
        Lfx/kotlin/classes/Shape$Empty;,
        Lfx/kotlin/classes/Shape$Polygon;,
        Lfx/kotlin/classes/Shape$Rect;
    }
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000$\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0002\u0008\u0003\n\u0002\u0010\u0006\n\u0002\u0008\u0004\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0002\u0018\u0002\u00086\u0018\u00002\u00020\u0001:\u0004\u0006\u0007\u0008\tB\t\u0008\u0004\u00a2\u0006\u0004\u0008\u0002\u0010\u0003J\u0006\u0010\u0004\u001a\u00020\u0005\u0082\u0001\u0004\n\u000b\u000c\r"
    }
    d2 = {
        "Lfx/kotlin/classes/Shape;",
        "",
        "<init>",
        "()V",
        "area",
        "",
        "Empty",
        "Circle",
        "Rect",
        "Polygon",
        "Lfx/kotlin/classes/Shape$Circle;",
        "Lfx/kotlin/classes/Shape$Empty;",
        "Lfx/kotlin/classes/Shape$Polygon;",
        "Lfx/kotlin/classes/Shape$Rect;"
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

    .line 12
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public synthetic constructor <init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V
    .registers 2

    invoke-direct {p0}, Lfx/kotlin/classes/Shape;-><init>()V

    return-void
.end method


# virtual methods
.method public final area()D
    .registers 5

    .line 18
    nop

    .line 19
    sget-object v0, Lfx/kotlin/classes/Shape$Empty;->INSTANCE:Lfx/kotlin/classes/Shape$Empty;

    invoke-static {p0, v0}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    const-wide/16 v0, 0x0

    goto :goto_0

    .line 20
    :cond_0
    instance-of v0, p0, Lfx/kotlin/classes/Shape$Circle;

    if-eqz v0, :cond_1

    move-object v0, p0

    check-cast v0, Lfx/kotlin/classes/Shape$Circle;

    invoke-virtual {v0}, Lfx/kotlin/classes/Shape$Circle;->getR()D

    move-result-wide v0

    const-wide v2, 0x400921f9f01b866eL    # 3.14159

    mul-double/2addr v0, v2

    move-object v2, p0

    check-cast v2, Lfx/kotlin/classes/Shape$Circle;

    invoke-virtual {v2}, Lfx/kotlin/classes/Shape$Circle;->getR()D

    move-result-wide v2

    mul-double/2addr v0, v2

    goto :goto_0

    .line 21
    :cond_1
    instance-of v0, p0, Lfx/kotlin/classes/Shape$Rect;

    if-eqz v0, :cond_2

    move-object v0, p0

    check-cast v0, Lfx/kotlin/classes/Shape$Rect;

    invoke-virtual {v0}, Lfx/kotlin/classes/Shape$Rect;->getW()D

    move-result-wide v0

    move-object v2, p0

    check-cast v2, Lfx/kotlin/classes/Shape$Rect;

    invoke-virtual {v2}, Lfx/kotlin/classes/Shape$Rect;->getH()D

    move-result-wide v2

    mul-double/2addr v0, v2

    goto :goto_0

    .line 22
    :cond_2
    instance-of v0, p0, Lfx/kotlin/classes/Shape$Polygon;

    if-eqz v0, :cond_3

    move-object v0, p0

    check-cast v0, Lfx/kotlin/classes/Shape$Polygon;

    invoke-virtual {v0}, Lfx/kotlin/classes/Shape$Polygon;->getSides()I

    move-result v0

    int-to-double v0, v0

    .line 23
    :goto_0
    return-wide v0

    .line 18
    :cond_3
    new-instance v0, Lkotlin/NoWhenBranchMatchedException;

    invoke-direct {v0}, Lkotlin/NoWhenBranchMatchedException;-><init>()V

    throw v0
.end method
