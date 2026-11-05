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

    iget p0, p0, Lfx/java/java17/Records$Range;->hi:I

    iget p1, p1, Lfx/java/java17/Records$Range;->hi:I

    if-ne p0, p1, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 2

    iget v0, p0, Lfx/java/java17/Records$Range;->lo:I

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    iget p0, p0, Lfx/java/java17/Records$Range;->hi:I

    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    filled-new-array {v0, p0}, [Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public constructor <init>(II)V
    .registers 5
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

    if-gt p1, p2, :cond_0

    iput p1, p0, Lfx/java/java17/Records$Range;->lo:I

    iput p2, p0, Lfx/java/java17/Records$Range;->hi:I

    return-void

    .line 50
    :cond_0
    new-instance p0, Ljava/lang/IllegalArgumentException;

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "lo > hi: "

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string p1, " > "

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p1

    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw p0
.end method


# virtual methods
.method public contains(I)Z
    .registers 3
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

    iget p0, p0, Lfx/java/java17/Records$Range;->hi:I

    if-ge p1, p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public final equals(Ljava/lang/Object;)Z
    .registers 2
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

    move-result p0

    return p0
.end method

.method public final hashCode()I
    .registers 2

    .line 47
    iget v0, p0, Lfx/java/java17/Records$Range;->lo:I

    iget p0, p0, Lfx/java/java17/Records$Range;->hi:I

    invoke-static {v0, p0}, Lfx/java/java17/Expr$Add$0;->m(II)I

    move-result p0

    return p0
.end method

.method public hi()I
    .registers 1

    .line 47
    iget p0, p0, Lfx/java/java17/Records$Range;->hi:I

    return p0
.end method

.method public length()I
    .registers 2

    .line 55
    iget v0, p0, Lfx/java/java17/Records$Range;->hi:I

    iget p0, p0, Lfx/java/java17/Records$Range;->lo:I

    sub-int/2addr v0, p0

    return v0
.end method

.method public lo()I
    .registers 1

    .line 47
    iget p0, p0, Lfx/java/java17/Records$Range;->lo:I

    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 47
    invoke-direct {p0}, Lfx/java/java17/Records$Range;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object p0

    const-class v0, Lfx/java/java17/Records$Range;

    const-string v1, "lo;hi"

    invoke-static {p0, v0, v1}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
