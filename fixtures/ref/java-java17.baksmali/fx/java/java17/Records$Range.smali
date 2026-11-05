.class public final Lfx/java/java17/Records$Range;
.super Lcom/android/tools/r8/RecordTag;
.source "Records.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Records;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Range"
.end annotation


# instance fields
.field private final hi:I

.field private final lo:I


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 4

    instance-of v0, p1, Lfx/java/java17/Records$Range;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Records$Range;

    iget v0, p0, Lfx/java/java17/Records$Range;->lo:I

    iget v1, p1, Lfx/java/java17/Records$Range;->lo:I

    if-ne v0, v1, :cond_0

    iget v0, p0, Lfx/java/java17/Records$Range;->hi:I

    iget p1, p1, Lfx/java/java17/Records$Range;->hi:I

    if-ne v0, p1, :cond_0

    const/4 p1, 0x1

    return p1

    :cond_0
    const/4 p1, 0x0

    return p1
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 3

    iget v0, p0, Lfx/java/java17/Records$Range;->lo:I

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    iget v1, p0, Lfx/java/java17/Records$Range;->hi:I

    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v1

    filled-new-array {v0, v1}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public constructor <init>(II)V
    .registers 6
    .param p1, "lo"    # I
    .param p2, "hi"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8000,
            0x8000
        }
        names = {
            "lo",
            "hi"
        }
    .end annotation

    .line 48
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V

    .line 49
    if-gt p1, p2, :cond_0

    .line 48
    iput p1, p0, Lfx/java/java17/Records$Range;->lo:I

    iput p2, p0, Lfx/java/java17/Records$Range;->hi:I

    .line 52
    return-void

    .line 50
    :cond_0
    new-instance v0, Ljava/lang/IllegalArgumentException;

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    const-string v2, "lo > hi: "

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    const-string v2, " > "

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, p2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    invoke-direct {v0, v1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v0
.end method


# virtual methods
.method public contains(I)Z
    .registers 3
    .param p1, "v"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "v"
        }
    .end annotation

    .line 59
    iget v0, p0, Lfx/java/java17/Records$Range;->lo:I

    if-lt p1, v0, :cond_0

    iget v0, p0, Lfx/java/java17/Records$Range;->hi:I

    if-ge p1, v0, :cond_0

    const/4 v0, 0x1

    goto :goto_0

    :cond_0
    const/4 v0, 0x0

    :goto_0
    return v0
.end method

.method public final equals(Ljava/lang/Object;)Z
    .registers 3
    .param p1, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 47
    invoke-direct {p0, p1}, Lfx/java/java17/Records$Range;->$record$equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .registers 3

    .line 47
    iget v0, p0, Lfx/java/java17/Records$Range;->lo:I

    iget v1, p0, Lfx/java/java17/Records$Range;->hi:I

    invoke-static {v0, v1}, Lfx/java/java17/Records$1MinMax$0;->m(II)I

    move-result v0

    return v0
.end method

.method public hi()I
    .registers 2

    .line 47
    iget v0, p0, Lfx/java/java17/Records$Range;->hi:I

    return v0
.end method

.method public length()I
    .registers 3

    .line 55
    iget v0, p0, Lfx/java/java17/Records$Range;->hi:I

    iget v1, p0, Lfx/java/java17/Records$Range;->lo:I

    sub-int/2addr v0, v1

    return v0
.end method

.method public lo()I
    .registers 2

    .line 47
    iget v0, p0, Lfx/java/java17/Records$Range;->lo:I

    return v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 47
    invoke-direct {p0}, Lfx/java/java17/Records$Range;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/java17/Records$Range;

    const-string v2, "lo;hi"

    invoke-static {v0, v1, v2}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
