.class public final Lfx/kotlin/objects/Event$Key;
.super Lfx/kotlin/objects/Event;
.source "SourceFile"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/kotlin/objects/Event;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Key"
.end annotation

.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000(\n\u0002\u0018\u0002\n\u0002\u0018\u0002\n\u0000\n\u0002\u0010\u000c\n\u0000\n\u0002\u0010\u000b\n\u0002\u0008\u000b\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0000\n\u0002\u0010\u000e\u0008\u0086\u0008\u0018\u00002\u00020\u0001B\u0017\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u0012\u0006\u0010\u0004\u001a\u00020\u0005\u00a2\u0006\u0004\u0008\u0006\u0010\u0007J\t\u0010\u000c\u001a\u00020\u0003H\u00c6\u0003J\t\u0010\r\u001a\u00020\u0005H\u00c6\u0003J\u001d\u0010\u000e\u001a\u00020\u00002\u0008\u0008\u0002\u0010\u0002\u001a\u00020\u00032\u0008\u0008\u0002\u0010\u0004\u001a\u00020\u0005H\u00c6\u0001J\u0014\u0010\u000f\u001a\u00020\u00052\u0008\u0010\u0010\u001a\u0004\u0018\u00010\u0011H\u00d6\u0083\u0004J\n\u0010\u0012\u001a\u00020\u0013H\u00d6\u0081\u0004J\n\u0010\u0014\u001a\u00020\u0015H\u00d6\u0081\u0004R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0008\u0010\tR\u0011\u0010\u0004\u001a\u00020\u0005\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\n\u0010\u000b"
    }
    d2 = {
        "Lfx/kotlin/objects/Event$Key;",
        "Lfx/kotlin/objects/Event;",
        "code",
        "",
        "shift",
        "",
        "<init>",
        "(CZ)V",
        "getCode",
        "()C",
        "getShift",
        "()Z",
        "component1",
        "component2",
        "copy",
        "equals",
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
.field private final code:C

.field private final shift:Z


# direct methods
.method public constructor <init>(CZ)V
    .registers 5

    const/4 v0, 0x2

    const/4 v1, 0x0

    .line 17
    invoke-direct {p0, v0, v1}, Lfx/kotlin/objects/Event;-><init>(ILkotlin/jvm/internal/DefaultConstructorMarker;)V

    iput-char p1, p0, Lfx/kotlin/objects/Event$Key;->code:C

    iput-boolean p2, p0, Lfx/kotlin/objects/Event$Key;->shift:Z

    return-void
.end method

.method public static synthetic copy$default(Lfx/kotlin/objects/Event$Key;CZILjava/lang/Object;)Lfx/kotlin/objects/Event$Key;
    .registers 5

    and-int/lit8 p4, p3, 0x1

    if-eqz p4, :cond_0

    iget-char p1, p0, Lfx/kotlin/objects/Event$Key;->code:C

    :cond_0
    and-int/lit8 p3, p3, 0x2

    if-eqz p3, :cond_1

    iget-boolean p2, p0, Lfx/kotlin/objects/Event$Key;->shift:Z

    :cond_1
    invoke-virtual {p0, p1, p2}, Lfx/kotlin/objects/Event$Key;->copy(CZ)Lfx/kotlin/objects/Event$Key;

    move-result-object p0

    return-object p0
.end method


# virtual methods
.method public final component1()C
    .registers 1

    iget-char p0, p0, Lfx/kotlin/objects/Event$Key;->code:C

    return p0
.end method

.method public final component2()Z
    .registers 1

    iget-boolean p0, p0, Lfx/kotlin/objects/Event$Key;->shift:Z

    return p0
.end method

.method public final copy(CZ)Lfx/kotlin/objects/Event$Key;
    .registers 3

    new-instance p0, Lfx/kotlin/objects/Event$Key;

    invoke-direct {p0, p1, p2}, Lfx/kotlin/objects/Event$Key;-><init>(CZ)V

    return-object p0
.end method

.method public equals(Ljava/lang/Object;)Z
    .registers 6

    const/4 v0, 0x1

    if-ne p0, p1, :cond_0

    return v0

    :cond_0
    instance-of v1, p1, Lfx/kotlin/objects/Event$Key;

    const/4 v2, 0x0

    if-nez v1, :cond_1

    return v2

    :cond_1
    check-cast p1, Lfx/kotlin/objects/Event$Key;

    iget-char v1, p0, Lfx/kotlin/objects/Event$Key;->code:C

    iget-char v3, p1, Lfx/kotlin/objects/Event$Key;->code:C

    if-eq v1, v3, :cond_2

    return v2

    :cond_2
    iget-boolean p0, p0, Lfx/kotlin/objects/Event$Key;->shift:Z

    iget-boolean p1, p1, Lfx/kotlin/objects/Event$Key;->shift:Z

    if-eq p0, p1, :cond_3

    return v2

    :cond_3
    return v0
.end method

.method public final getCode()C
    .registers 1

    .line 17
    iget-char p0, p0, Lfx/kotlin/objects/Event$Key;->code:C

    return p0
.end method

.method public final getShift()Z
    .registers 1

    .line 17
    iget-boolean p0, p0, Lfx/kotlin/objects/Event$Key;->shift:Z

    return p0
.end method

.method public hashCode()I
    .registers 2

    iget-char v0, p0, Lfx/kotlin/objects/Event$Key;->code:C

    invoke-static {v0}, Ljava/lang/Character;->hashCode(C)I

    move-result v0

    mul-int/lit8 v0, v0, 0x1f

    iget-boolean p0, p0, Lfx/kotlin/objects/Event$Key;->shift:Z

    invoke-static {p0}, Ljava/lang/Boolean;->hashCode(Z)I

    move-result p0

    add-int/2addr p0, v0

    return p0
.end method

.method public toString()Ljava/lang/String;
    .registers 4

    iget-char v0, p0, Lfx/kotlin/objects/Event$Key;->code:C

    iget-boolean p0, p0, Lfx/kotlin/objects/Event$Key;->shift:Z

    new-instance v1, Ljava/lang/StringBuilder;

    const-string v2, "Key(code="

    invoke-direct {v1, v2}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    const-string v0, ", shift="

    invoke-virtual {v1, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    const-string p0, ")"

    invoke-virtual {v1, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
