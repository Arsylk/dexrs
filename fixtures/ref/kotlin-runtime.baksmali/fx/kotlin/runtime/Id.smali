.class public final Lfx/kotlin/runtime/Id;
.super Ljava/lang/Object;
.source "Runtime.kt"


# annotations
.annotation runtime Lkotlin/Metadata;
    d1 = {
        "\u0000&\n\u0002\u0018\u0002\n\u0002\u0010\u0000\n\u0000\n\u0002\u0010\u0008\n\u0002\u0008\u0007\n\u0002\u0010\u000b\n\u0002\u0008\u0006\n\u0002\u0010\u000e\n\u0002\u0008\u0002\n\u0002\u0018\u0002\u0008\u0087@\u0018\u00002\u00020\u0001B\u000f\u0012\u0006\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0004\u0008\u0004\u0010\u0005J\r\u0010\u0008\u001a\u00020\u0000\u00a2\u0006\u0004\u0008\t\u0010\u0005J\u001b\u0010\n\u001a\u00020\u000b2\u0008\u0010\u000c\u001a\u0004\u0018\u00010\u0001H\u00d6\u0083\u0004\u00a2\u0006\u0004\u0008\r\u0010\u000eJ\u0011\u0010\u000f\u001a\u00020\u0003H\u00d6\u0081\u0004\u00a2\u0006\u0004\u0008\u0010\u0010\u0005J\u0011\u0010\u0011\u001a\u00020\u0012H\u00d6\u0081\u0004\u00a2\u0006\u0004\u0008\u0013\u0010\u0014R\u0011\u0010\u0002\u001a\u00020\u0003\u00a2\u0006\u0008\n\u0000\u001a\u0004\u0008\u0006\u0010\u0007\u0088\u0001\u0002\u00ca\u0001\u0002\u0008\u0015"
    }
    d2 = {
        "Lfx/kotlin/runtime/Id;",
        "",
        "raw",
        "",
        "constructor-impl",
        "(I)I",
        "getRaw",
        "()I",
        "next",
        "next-JVBddb0",
        "equals",
        "",
        "other",
        "equals-impl",
        "(ILjava/lang/Object;)Z",
        "hashCode",
        "hashCode-impl",
        "toString",
        "",
        "toString-impl",
        "(I)Ljava/lang/String;",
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
.field private final raw:I


# direct methods
.method private synthetic constructor <init>(I)V
    .registers 2
    .param p1, "raw"    # I

    .line 110
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/kotlin/runtime/Id;->raw:I

    return-void
.end method

.method public static final synthetic box-impl(I)Lfx/kotlin/runtime/Id;
    .registers 2

    new-instance v0, Lfx/kotlin/runtime/Id;

    invoke-direct {v0, p0}, Lfx/kotlin/runtime/Id;-><init>(I)V

    return-object v0
.end method

.method public static constructor-impl(I)I
    .registers 1

    return p0
.end method

.method public static equals-impl(ILjava/lang/Object;)Z
    .registers 4

    instance-of v0, p1, Lfx/kotlin/runtime/Id;

    const/4 v1, 0x0

    if-nez v0, :cond_0

    return v1

    :cond_0
    move-object v0, p1

    check-cast v0, Lfx/kotlin/runtime/Id;

    invoke-virtual {v0}, Lfx/kotlin/runtime/Id;->unbox-impl()I

    move-result v0

    if-eq p0, v0, :cond_1

    return v1

    :cond_1
    const/4 v0, 0x1

    return v0
.end method

.method public static final equals-impl0(II)Z
    .registers 3

    if-ne p0, p1, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public static hashCode-impl(I)I
    .registers 2

    invoke-static {p0}, Ljava/lang/Integer;->hashCode(I)I

    move-result v0

    return v0
.end method

.method public static final next-JVBddb0(I)I
    .registers 2
    .param p0, "arg0"    # I

    .line 111
    add-int/lit8 v0, p0, 0x1

    invoke-static {v0}, Lfx/kotlin/runtime/Id;->constructor-impl(I)I

    move-result v0

    return v0
.end method

.method public static toString-impl(I)Ljava/lang/String;
    .registers 3

    new-instance v0, Ljava/lang/StringBuilder;

    invoke-direct {v0}, Ljava/lang/StringBuilder;-><init>()V

    const-string v1, "Id(raw="

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, p0}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v0

    const-string v1, ")"

    invoke-virtual {v0, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method


# virtual methods
.method public equals(Ljava/lang/Object;)Z
    .registers 3

    iget v0, p0, Lfx/kotlin/runtime/Id;->raw:I

    invoke-static {v0, p1}, Lfx/kotlin/runtime/Id;->equals-impl(ILjava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public final getRaw()I
    .registers 2

    .line 110
    iget v0, p0, Lfx/kotlin/runtime/Id;->raw:I

    return v0
.end method

.method public hashCode()I
    .registers 2

    iget v0, p0, Lfx/kotlin/runtime/Id;->raw:I

    invoke-static {v0}, Lfx/kotlin/runtime/Id;->hashCode-impl(I)I

    move-result v0

    return v0
.end method

.method public toString()Ljava/lang/String;
    .registers 2

    iget v0, p0, Lfx/kotlin/runtime/Id;->raw:I

    invoke-static {v0}, Lfx/kotlin/runtime/Id;->toString-impl(I)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public final synthetic unbox-impl()I
    .registers 2

    iget v0, p0, Lfx/kotlin/runtime/Id;->raw:I

    return v0
.end method
