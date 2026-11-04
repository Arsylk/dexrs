.class public final Lfx/kotlin/classes/Shape$Rect;
.super Lfx/kotlin/classes/Shape;
.source "Classes.kt"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/classes/Shape;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Rect"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000(\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0000\n\u0002\u0010\u0006\n\u0002\u0008\n\n\u0002\u0010\u000b\n\u0000\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010\u000e\u0008\u0086\u0008\u0018\u00002\u00020\u0001B\u0017\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u0012\u0006\u0010\u0004\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0005\u0010\u0006J\t\u0010\n\u001a\u00020\u0003H\u00c6\u0003J\t\u0010\u000b\u001a\u00020\u0003H\u00c6\u0003J\u001d\u0010\u000c\u001a\u00020\u00002\u0008\u0008\u0002\u0010\u0002\u001a\u00020\u00032\u0008\u0008\u0002\u0010\u0004\u001a\u00020\u0003H\u00c6\u0001J\u0014\u0010\r\u001a\u00020\u000e2\u0008\u0010\u000f\u001a\u0004\u0018\u00010\u0010H\u00d6\u0083\u0004J\n\u0010\u0011\u001a\u00020\u0012H\u00d6\u0081\u0004J\n\u0010\u0013\u001a\u00020\u0014H\u00d6\u0081\u0004R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0007\u0010\u0008R\u0011\u0010\u0004\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\t\u0010\u0008"
    }
    d2 = {
        "Lfx/kotlin/classes/Shape$Rect;",
        "Lfx/kotlin/classes/Shape;",
        "w",
        "",
        "h",
        "<init>",
        "(DD)V",
        "getW",
        "()D",
        "getH",
        "component1",
        "component2",
        "copy",
        "equals",
        "",
        "other",
        "",
        "hashCode",
        "",
        "toString",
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


# instance fields
.field private final h:D

.field private final w:D


# direct methods
.method public constructor <init>(DD)V
    .registers 6
    .param p1, "w"    # D
    .param p3, "h"    # D

    .line 15
    const/4 v0, 0x0

    invoke-direct {p0, v0}, Lfx/kotlin/classes/Shape;-><init>(Lkotlin/jvm/internal/DefaultConstructorMarker;)V

    iput-wide p1, p0, Lfx/kotlin/classes/Shape$Rect;->w:D

    iput-wide p3, p0, Lfx/kotlin/classes/Shape$Rect;->h:D

    return-void
.end method

.method public static synthetic copy$default(Lfx/kotlin/classes/Shape$Rect;DDILjava/lang/Object;)Lfx/kotlin/classes/Shape$Rect;
    .registers 7

    and-int/lit8 p6, p5, 0x1

    if-eqz p6, :cond_0

    iget-wide p1, p0, Lfx/kotlin/classes/Shape$Rect;->w:D

    :cond_0
    and-int/lit8 p5, p5, 0x2

    if-eqz p5, :cond_1

    iget-wide p3, p0, Lfx/kotlin/classes/Shape$Rect;->h:D

    :cond_1
    invoke-virtual {p0, p1, p2, p3, p4}, Lfx/kotlin/classes/Shape$Rect;->copy(DD)Lfx/kotlin/classes/Shape$Rect;

    move-result-object p0

    return-object p0
.end method


# virtual methods
.method public final component1()D
    .registers 3

    iget-wide v0, p0, Lfx/kotlin/classes/Shape$Rect;->w:D

    return-wide v0
.end method

.method public final component2()D
    .registers 3

    iget-wide v0, p0, Lfx/kotlin/classes/Shape$Rect;->h:D

    return-wide v0
.end method

.method public final copy(DD)Lfx/kotlin/classes/Shape$Rect;
    .registers 6

    new-instance v0, Lfx/kotlin/classes/Shape$Rect;

    invoke-direct {v0, p1, p2, p3, p4}, Lfx/kotlin/classes/Shape$Rect;-><init>(DD)V

    return-object v0
.end method

.method public equals(Ljava/lang/Object;)Z
    .registers 9

    const/4 v0, 0x1

    if-ne p0, p1, :cond_0

    return v0

    :cond_0
    instance-of v1, p1, Lfx/kotlin/classes/Shape$Rect;

    const/4 v2, 0x0

    if-nez v1, :cond_1

    return v2

    :cond_1
    move-object v1, p1

    check-cast v1, Lfx/kotlin/classes/Shape$Rect;

    iget-wide v3, p0, Lfx/kotlin/classes/Shape$Rect;->w:D

    iget-wide v5, v1, Lfx/kotlin/classes/Shape$Rect;->w:D

    invoke-static {v3, v4, v5, v6}, Ljava/lang/Double;->compare(DD)I

    move-result v3

    if-eqz v3, :cond_2

    return v2

    :cond_2
    iget-wide v3, p0, Lfx/kotlin/classes/Shape$Rect;->h:D

    iget-wide v5, v1, Lfx/kotlin/classes/Shape$Rect;->h:D

    invoke-static {v3, v4, v5, v6}, Ljava/lang/Double;->compare(DD)I

    move-result v1

    if-eqz v1, :cond_3

    return v2

    :cond_3
    return v0
.end method

.method public final getH()D
    .registers 3

    .line 15
    iget-wide v0, p0, Lfx/kotlin/classes/Shape$Rect;->h:D

    return-wide v0
.end method

.method public final getW()D
    .registers 3

    .line 15
    iget-wide v0, p0, Lfx/kotlin/classes/Shape$Rect;->w:D

    return-wide v0
.end method

.method public hashCode()I
    .registers 5

    iget-wide v0, p0, Lfx/kotlin/classes/Shape$Rect;->w:D

    invoke-static {v0, v1}, Ljava/lang/Double;->hashCode(D)I

    move-result v0

    mul-int/lit8 v1, v0, 0x1f

    iget-wide v2, p0, Lfx/kotlin/classes/Shape$Rect;->h:D

    invoke-static {v2, v3}, Ljava/lang/Double;->hashCode(D)I

    move-result v2

    add-int/2addr v1, v2

    return v1
.end method

.method public toString()Ljava/lang/String;
    .registers 7

    iget-wide v0, p0, Lfx/kotlin/classes/Shape$Rect;->w:D

    iget-wide v2, p0, Lfx/kotlin/classes/Shape$Rect;->h:D

    new-instance v4, Ljava/lang/StringBuilder;

    invoke-direct {v4}, Ljava/lang/StringBuilder;-><init>()V

    const-string v5, "Rect(w="

    invoke-virtual {v4, v5}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v4

    invoke-virtual {v4, v0, v1}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, ", h="

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v2, v3}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, ")"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
