.class public final Lfx/kotlin/strings/Item;
.super Ljava/lang/Object;
.source "SourceFile"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000&\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u000e\n\u0000\n\u0002\u0010\u0006\n\u0002\u0008\n\n\u0002\u0010\u000b\n\u0002\u0008\u0002\n\u0002\u0010\u0008\n\u0000\u0008\u0086\u0008\u0018\u00002\u00020\u0001B\u0017\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u0012\u0006\u0010\u0004\u001a\u00020\u0005\u00a2\u0006\u0004\u0008\u0006\u0010\u0007J\t\u0010\u000c\u001a\u00020\u0003H\u00c6\u0003J\t\u0010\r\u001a\u00020\u0005H\u00c6\u0003J\u001d\u0010\u000e\u001a\u00020\u00002\u0008\u0008\u0002\u0010\u0002\u001a\u00020\u00032\u0008\u0008\u0002\u0010\u0004\u001a\u00020\u0005H\u00c6\u0001J\u0014\u0010\u000f\u001a\u00020\u00102\u0008\u0010\u0011\u001a\u0004\u0018\u00010\u0001H\u00d6\u0083\u0004J\n\u0010\u0012\u001a\u00020\u0013H\u00d6\u0081\u0004J\n\u0010\u0014\u001a\u00020\u0003H\u00d6\u0081\u0004R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0008\u0010\tR\u0011\u0010\u0004\u001a\u00020\u0005\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\n\u0010\u000b"
    }
    d2 = {
        "Lfx/kotlin/strings/Item;",
        "",
        "name",
        "",
        "price",
        "",
        "<init>",
        "(Ljava/lang/String;D)V",
        "getName",
        "()Ljava/lang/String;",
        "getPrice",
        "()D",
        "component1",
        "component2",
        "copy",
        "equals",
        "",
        "other",
        "hashCode",
        "",
        "toString"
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
.field private final name:Ljava/lang/String;

.field private final price:D


# direct methods
.method public constructor <init>(Ljava/lang/String;D)V
    .registers 4

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/kotlin/strings/Item;->name:Ljava/lang/String;

    iput-wide p2, p0, Lfx/kotlin/strings/Item;->price:D

    return-void
.end method

.method public static synthetic copy$default(Lfx/kotlin/strings/Item;Ljava/lang/String;DILjava/lang/Object;)Lfx/kotlin/strings/Item;
    .registers 6

    and-int/lit8 p5, p4, 0x1

    if-eqz p5, :cond_0

    iget-object p1, p0, Lfx/kotlin/strings/Item;->name:Ljava/lang/String;

    :cond_0
    and-int/lit8 p4, p4, 0x2

    if-eqz p4, :cond_1

    iget-wide p2, p0, Lfx/kotlin/strings/Item;->price:D

    :cond_1
    invoke-virtual {p0, p1, p2, p3}, Lfx/kotlin/strings/Item;->copy(Ljava/lang/String;D)Lfx/kotlin/strings/Item;

    move-result-object p0

    return-object p0
.end method


# virtual methods
.method public final component1()Ljava/lang/String;
    .registers 1

    iget-object p0, p0, Lfx/kotlin/strings/Item;->name:Ljava/lang/String;

    return-object p0
.end method

.method public final component2()D
    .registers 3

    iget-wide v0, p0, Lfx/kotlin/strings/Item;->price:D

    return-wide v0
.end method

.method public final copy(Ljava/lang/String;D)Lfx/kotlin/strings/Item;
    .registers 4

    invoke-virtual {p1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    new-instance p0, Lfx/kotlin/strings/Item;

    invoke-direct {p0, p1, p2, p3}, Lfx/kotlin/strings/Item;-><init>(Ljava/lang/String;D)V

    return-object p0
.end method

.method public equals(Ljava/lang/Object;)Z
    .registers 7

    const/4 v0, 0x1

    if-ne p0, p1, :cond_0

    return v0

    :cond_0
    instance-of v1, p1, Lfx/kotlin/strings/Item;

    const/4 v2, 0x0

    if-nez v1, :cond_1

    return v2

    :cond_1
    check-cast p1, Lfx/kotlin/strings/Item;

    iget-object v1, p0, Lfx/kotlin/strings/Item;->name:Ljava/lang/String;

    iget-object v3, p1, Lfx/kotlin/strings/Item;->name:Ljava/lang/String;

    invoke-static {v1, v3}, Lkotlin/jvm/internal/Intrinsics;->areEqual(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v1

    if-nez v1, :cond_2

    return v2

    :cond_2
    iget-wide v3, p0, Lfx/kotlin/strings/Item;->price:D

    iget-wide p0, p1, Lfx/kotlin/strings/Item;->price:D

    invoke-static {v3, v4, p0, p1}, Ljava/lang/Double;->compare(DD)I

    move-result p0

    if-eqz p0, :cond_3

    return v2

    :cond_3
    return v0
.end method

.method public final getName()Ljava/lang/String;
    .registers 1

    .line 3
    iget-object p0, p0, Lfx/kotlin/strings/Item;->name:Ljava/lang/String;

    return-object p0
.end method

.method public final getPrice()D
    .registers 3

    .line 3
    iget-wide v0, p0, Lfx/kotlin/strings/Item;->price:D

    return-wide v0
.end method

.method public hashCode()I
    .registers 4

    iget-object v0, p0, Lfx/kotlin/strings/Item;->name:Ljava/lang/String;

    invoke-virtual {v0}, Ljava/lang/String;->hashCode()I

    move-result v0

    mul-int/lit8 v0, v0, 0x1f

    iget-wide v1, p0, Lfx/kotlin/strings/Item;->price:D

    invoke-static {v1, v2}, Ljava/lang/Double;->hashCode(D)I

    move-result p0

    add-int/2addr p0, v0

    return p0
.end method

.method public toString()Ljava/lang/String;
    .registers 5

    iget-object v0, p0, Lfx/kotlin/strings/Item;->name:Ljava/lang/String;

    iget-wide v1, p0, Lfx/kotlin/strings/Item;->price:D

    new-instance p0, Ljava/lang/StringBuilder;

    const-string v3, "Item(name="

    invoke-direct {p0, v3}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v0, ", price="

    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0, v1, v2}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    const-string v0, ")"

    invoke-virtual {p0, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {p0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
