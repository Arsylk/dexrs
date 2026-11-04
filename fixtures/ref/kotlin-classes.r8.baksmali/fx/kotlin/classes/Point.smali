.class public final Lfx/kotlin/classes/Point;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000\u001e\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u000c\n\u0002\u0010\u000b\n\u0002\u0008\u0003\n\u0002\u0010\u000e\u0008\u0086\u0008\u0018\u00002\u00020\u0001B\u0017\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u0012\u0006\u0010\u0004\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0005\u0010\u0006J\t\u0010\u000c\u001a\u00020\u0003H\u00c6\u0003J\t\u0010\r\u001a\u00020\u0003H\u00c6\u0003J\u001d\u0010\u000e\u001a\u00020\u00002\u0008\u0008\u0002\u0010\u0002\u001a\u00020\u00032\u0008\u0008\u0002\u0010\u0004\u001a\u00020\u0003H\u00c6\u0001J\u0014\u0010\u000f\u001a\u00020\u00102\u0008\u0010\u0011\u001a\u0004\u0018\u00010\u0001H\u00d6\u0083\u0004J\n\u0010\u0012\u001a\u00020\u0003H\u00d6\u0081\u0004J\n\u0010\u0013\u001a\u00020\u0014H\u00d6\u0081\u0004R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0007\u0010\u0008R\u0011\u0010\u0004\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\t\u0010\u0008R\u0011\u0010\n\u001a\u00020\u00038F\u00a2\u0006\u0006\u001a\u0004\u0008\u000b\u0010\u0008"
    }
    d2 = {
        "Lfx/kotlin/classes/Point;",
        "",
        "x",
        "",
        "y",
        "<init>",
        "(II)V",
        "getX",
        "()I",
        "getY",
        "norm",
        "getNorm",
        "component1",
        "component2",
        "copy",
        "equals",
        "",
        "other",
        "hashCode",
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
.field private final x:I

.field private final y:I


# direct methods
.method public constructor <init>(II)V
    .registers 3

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/classes/Point;->x:I

    iput p2, p0, Lfx/kotlin/classes/Point;->y:I

    return-void
.end method

.method public static synthetic copy$default(Lfx/kotlin/classes/Point;IIILjava/lang/Object;)Lfx/kotlin/classes/Point;
    .registers 5

    and-int/lit8 p4, p3, 0x1

    if-eqz p4, :cond_0

    iget p1, p0, Lfx/kotlin/classes/Point;->x:I

    :cond_0
    and-int/lit8 p3, p3, 0x2

    if-eqz p3, :cond_1

    iget p2, p0, Lfx/kotlin/classes/Point;->y:I

    :cond_1
    invoke-virtual {p0, p1, p2}, Lfx/kotlin/classes/Point;->copy(II)Lfx/kotlin/classes/Point;

    move-result-object p0

    return-object p0
.end method


# virtual methods
.method public final component1()I
    .registers 1

    iget p0, p0, Lfx/kotlin/classes/Point;->x:I

    return p0
.end method

.method public final component2()I
    .registers 1

    iget p0, p0, Lfx/kotlin/classes/Point;->y:I

    return p0
.end method

.method public final copy(II)Lfx/kotlin/classes/Point;
    .registers 3

    new-instance p0, Lfx/kotlin/classes/Point;

    invoke-direct {p0, p1, p2}, Lfx/kotlin/classes/Point;-><init>(II)V

    return-object p0
.end method

.method public equals(Ljava/lang/Object;)Z
    .registers 6

    const/4 v0, 0x1

    if-ne p0, p1, :cond_0

    return v0

    :cond_0
    instance-of v1, p1, Lfx/kotlin/classes/Point;

    const/4 v2, 0x0

    if-nez v1, :cond_1

    return v2

    :cond_1
    check-cast p1, Lfx/kotlin/classes/Point;

    iget v1, p0, Lfx/kotlin/classes/Point;->x:I

    iget v3, p1, Lfx/kotlin/classes/Point;->x:I

    if-eq v1, v3, :cond_2

    return v2

    :cond_2
    iget p0, p0, Lfx/kotlin/classes/Point;->y:I

    iget p1, p1, Lfx/kotlin/classes/Point;->y:I

    if-eq p0, p1, :cond_3

    return v2

    :cond_3
    return v0
.end method

.method public final getNorm()I
    .registers 2

    .line 5
    iget v0, p0, Lfx/kotlin/classes/Point;->x:I

    mul-int/2addr v0, v0

    iget p0, p0, Lfx/kotlin/classes/Point;->y:I

    mul-int/2addr p0, p0

    add-int/2addr p0, v0

    return p0
.end method

.method public final getX()I
    .registers 1

    .line 4
    iget p0, p0, Lfx/kotlin/classes/Point;->x:I

    return p0
.end method

.method public final getY()I
    .registers 1

    .line 4
    iget p0, p0, Lfx/kotlin/classes/Point;->y:I

    return p0
.end method

.method public hashCode()I
    .registers 2

    iget v0, p0, Lfx/kotlin/classes/Point;->x:I

    invoke-static {v0}, Ljava/lang/Integer;->hashCode(I)I

    move-result v0

    mul-int/lit8 v0, v0, 0x1f

    iget p0, p0, Lfx/kotlin/classes/Point;->y:I

    invoke-static {p0}, Ljava/lang/Integer;->hashCode(I)I

    move-result p0

    add-int/2addr p0, v0

    return p0
.end method

.method public toString()Ljava/lang/String;
    .registers 4

    iget v0, p0, Lfx/kotlin/classes/Point;->x:I

    iget p0, p0, Lfx/kotlin/classes/Point;->y:I

    new-instance v1, Ljava/lang/StringBuilder;

    const-string v2, "Point(x="

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string v0, ", y="

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string p0, ")"

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
