.class public final Lfx/kotlin/objects/Event$Key;
.super Lfx/kotlin/objects/Event;
.source "Objects.kt"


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
    .param p1, "code"    # C
    .param p2, "shift"    # Z

    .line 17
    const/4 v0, 0x2

    const/4 v1, 0x0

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
    .registers 2

    iget-char v0, p0, Lfx/kotlin/objects/Event$Key;->code:C

    return v0
.end method

.method public final component2()Z
    .registers 2

    iget-boolean v0, p0, Lfx/kotlin/objects/Event$Key;->shift:Z

    return v0
.end method

.method public final copy(CZ)Lfx/kotlin/objects/Event$Key;
    .registers 4

    new-instance v0, Lfx/kotlin/objects/Event$Key;

    invoke-direct {v0, p1, p2}, Lfx/kotlin/objects/Event$Key;-><init>(CZ)V

    return-object v0
.end method

.method public equals(Ljava/lang/Object;)Z
    .registers 7

    const/4 v0, 0x1

    if-ne p0, p1, :cond_0

    return v0

    :cond_0
    instance-of v1, p1, Lfx/kotlin/objects/Event$Key;

    const/4 v2, 0x0

    if-nez v1, :cond_1

    return v2

    :cond_1
    move-object v1, p1

    check-cast v1, Lfx/kotlin/objects/Event$Key;

    iget-char v3, p0, Lfx/kotlin/objects/Event$Key;->code:C

    iget-char v4, v1, Lfx/kotlin/objects/Event$Key;->code:C

    if-eq v3, v4, :cond_2

    return v2

    :cond_2
    iget-boolean v3, p0, Lfx/kotlin/objects/Event$Key;->shift:Z

    iget-boolean v1, v1, Lfx/kotlin/objects/Event$Key;->shift:Z

    if-eq v3, v1, :cond_3

    return v2

    :cond_3
    return v0
.end method

.method public final getCode()C
    .registers 2

    .line 17
    iget-char v0, p0, Lfx/kotlin/objects/Event$Key;->code:C

    return v0
.end method

.method public final getShift()Z
    .registers 2

    .line 17
    iget-boolean v0, p0, Lfx/kotlin/objects/Event$Key;->shift:Z

    return v0
.end method

.method public hashCode()I
    .registers 4

    iget-char v0, p0, Lfx/kotlin/objects/Event$Key;->code:C

    invoke-static {v0}, Ljava/lang/Character;->hashCode(C)I

    move-result v0

    mul-int/lit8 v1, v0, 0x1f

    iget-boolean v2, p0, Lfx/kotlin/objects/Event$Key;->shift:Z

    invoke-static {v2}, Ljava/lang/Boolean;->hashCode(Z)I

    move-result v2

    add-int/2addr v1, v2

    return v1
.end method

.method public toString()Ljava/lang/String;
    .registers 5

    iget-char v0, p0, Lfx/kotlin/objects/Event$Key;->code:C

    iget-boolean v1, p0, Lfx/kotlin/objects/Event$Key;->shift:Z

    new-instance v2, Ljava/lang/StringBuilder;

    invoke-direct {v2}, Ljava/lang/StringBuilder;-><init>()V

    const-string v3, "Key(code="

    invoke-virtual {v2, v3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v2

    invoke-virtual {v2, v0}, Ljava/lang/StringBuilder;->append(C)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v2, ", shift="

    invoke-virtual {v0, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Z)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, ")"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
