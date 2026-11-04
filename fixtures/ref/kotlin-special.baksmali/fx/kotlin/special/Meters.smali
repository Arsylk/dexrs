.class public final Lfx/kotlin/special/Meters;
.super Ljava/lang/Object;
.source "Special.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000.\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0006\n\u0002\u0008\u000b\n\u0002\u0010\u000e\n\u0002\u0008\u0003\n\u0002\u0010\u000b\n\u0002\u0008\u0004\n\u0002\u0010\u0008\n\u0002\u0008\u0002\n\u0002\u0018\u0002\u0008\u0087@\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\u0018\u0010\u0008\u001a\u00020\u00002\u0006\u0010\t\u001a\u00020\u0000H\u0086\u0002\u00a2\u0006\u0004\u0008\n\u0010\u000bJ\r\u0010\u000c\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\r\u0010\u0005J\u0011\u0010\u000e\u001a\u00020\u000fH\u0096\u0080\u0004\u00a2\u0006\u0004\u0008\u0010\u0010\u0011J\u001b\u0010\u0012\u001a\u00020\u00132\u0008\u0010\u0014\u001a\u0004\u0018\u00010\u0001H\u00d6\u0083\u0004\u00a2\u0006\u0004\u0008\u0015\u0010\u0016J\u0011\u0010\u0017\u001a\u00020\u0018H\u00d6\u0081\u0004\u00a2\u0006\u0004\u0008\u0019\u0010\u001aR\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007\u0088\u0001\u0002\u00ca\u0001\u0002\u0008\u001b"
    }
    d2 = {
        "Lfx/kotlin/special/Meters;",
        "",
        "value",
        "",
        "constructor-impl",
        "(D)D",
        "getValue",
        "()D",
        "plus",
        "o",
        "plus-JkkyS9M",
        "(DD)D",
        "toFeet",
        "toFeet-impl",
        "toString",
        "",
        "toString-impl",
        "(D)Ljava/lang/String;",
        "equals",
        "",
        "other",
        "equals-impl",
        "(DLjava/lang/Object;)Z",
        "hashCode",
        "",
        "hashCode-impl",
        "(D)I",
        "Lkotlin/jvm/JvmInline;"
    }
    k = 0x1
    mv = {
        0x2,
        0x4,
        0x0
    }
    xi = 0x30
.end annotation

.annotation runtime Lkotlin/jvm/JvmInline;
.end annotation


# instance fields
.field private final value:D


# direct methods
.method private synthetic constructor <init>(D)V
    .registers 3
    .param p1, "value"    # D

    .line 17
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-wide p1, p0, Lfx/kotlin/special/Meters;->value:D

    return-void
.end method

.method public static final synthetic box-impl(D)Lfx/kotlin/special/Meters;
    .registers 3

    new-instance v0, Lfx/kotlin/special/Meters;

    invoke-direct {v0, p0, p1}, Lfx/kotlin/special/Meters;-><init>(D)V

    return-object v0
.end method

.method public static constructor-impl(D)D
    .registers 2

    return-wide p0
.end method

.method public static equals-impl(DLjava/lang/Object;)Z
    .registers 7

    instance-of v0, p2, Lfx/kotlin/special/Meters;

    const/4 v1, 0x0

    if-nez v0, :cond_0

    return v1

    :cond_0
    move-object v0, p2

    check-cast v0, Lfx/kotlin/special/Meters;

    invoke-virtual {v0}, Lfx/kotlin/special/Meters;->unbox-impl()D

    move-result-wide v2

    invoke-static {p0, p1, v2, v3}, Ljava/lang/Double;->compare(DD)I

    move-result v0

    if-eqz v0, :cond_1

    return v1

    :cond_1
    const/4 v0, 0x1

    return v0
.end method

.method public static final equals-impl0(DD)Z
    .registers 5

    invoke-static {p0, p1, p2, p3}, Ljava/lang/Double;->compare(DD)I

    move-result v0

    if-nez v0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public static hashCode-impl(D)I
    .registers 3

    invoke-static {p0, p1}, Ljava/lang/Double;->hashCode(D)I

    move-result v0

    return v0
.end method

.method public static final plus-JkkyS9M(DD)D
    .registers 6
    .param p0, "arg0"    # D
    .param p2, "o"    # D

    .line 18
    add-double v0, p0, p2

    invoke-static {v0, v1}, Lfx/kotlin/special/Meters;->constructor-impl(D)D

    move-result-wide v0

    return-wide v0
.end method

.method public static final toFeet-impl(D)D
    .registers 4
    .param p0, "arg0"    # D

    .line 19
    const-wide v0, 0x400a3f290abb44e5L    # 3.28084

    mul-double/2addr v0, p0

    return-wide v0
.end method

.method public static toString-impl(D)Ljava/lang/String;
    .registers 4
    .param p0, "arg0"    # D

    .line 20
    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    invoke-virtual {v0, p0, p1}, Ljava/lang/StringBuilder;->append(D)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, "m"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method


# virtual methods
.method public equals(Ljava/lang/Object;)Z
    .registers 4

    iget-wide v0, p0, Lfx/kotlin/special/Meters;->value:D

    invoke-static {v0, v1, p1}, Lfx/kotlin/special/Meters;->equals-impl(DLjava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public final getValue()D
    .registers 3

    .line 17
    iget-wide v0, p0, Lfx/kotlin/special/Meters;->value:D

    return-wide v0
.end method

.method public hashCode()I
    .registers 3

    iget-wide v0, p0, Lfx/kotlin/special/Meters;->value:D

    invoke-static {v0, v1}, Lfx/kotlin/special/Meters;->hashCode-impl(D)I

    move-result v0

    return v0
.end method

.method public toString()Ljava/lang/String;
    .registers 3

    .line 20
    iget-wide v0, p0, Lfx/kotlin/special/Meters;->value:D

    invoke-static {v0, v1}, Lfx/kotlin/special/Meters;->toString-impl(D)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public final synthetic unbox-impl()D
    .registers 3

    iget-wide v0, p0, Lfx/kotlin/special/Meters;->value:D

    return-wide v0
.end method
