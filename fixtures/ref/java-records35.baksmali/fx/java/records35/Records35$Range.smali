.class public final Lfx/java/records35/Records35$Range;
.super Ljava/lang/Record;
.source "Records35.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/records35/Records35;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Range"
.end annotation


# instance fields
.field private final end:I

.field private final start:I


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 4

    instance-of v0, p1, Lfx/java/records35/Records35$Range;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/records35/Records35$Range;

    iget v0, p0, Lfx/java/records35/Records35$Range;->start:I

    iget v1, p1, Lfx/java/records35/Records35$Range;->start:I

    if-ne v0, v1, :cond_0

    iget v0, p0, Lfx/java/records35/Records35$Range;->end:I

    iget p1, p1, Lfx/java/records35/Records35$Range;->end:I

    if-ne v0, p1, :cond_0

    const/4 p1, 0x1

    return p1

    :cond_0
    const/4 p1, 0x0

    return p1
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 3

    iget v0, p0, Lfx/java/records35/Records35$Range;->start:I

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    iget v1, p0, Lfx/java/records35/Records35$Range;->end:I

    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v1

    filled-new-array {v0, v1}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public constructor <init>(II)V
    .registers 6
    .param p1, "start"    # I
    .param p2, "end"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x8000,
            0x8000
        }
        names = {
            "start",
            "end"
        }
    .end annotation

    .line 17
    invoke-direct {p0}, Ljava/lang/Record;-><init>()V

    .line 18
    if-lt p2, p1, :cond_0

    .line 17
    iput p1, p0, Lfx/java/records35/Records35$Range;->start:I

    iput p2, p0, Lfx/java/records35/Records35$Range;->end:I

    .line 21
    return-void

    .line 19
    :cond_0
    new-instance v0, Ljava/lang/IllegalArgumentException;

    new-instance v1, Ljava/lang/StringBuilder;

    invoke-direct {v1}, Ljava/lang/StringBuilder;-><init>()V

    const-string v2, "end < start: "

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, p2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    const-string v2, " < "

    invoke-virtual {v1, v2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    move-result-object v1

    invoke-virtual {v1}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object v1

    invoke-direct {v0, v1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v0
.end method


# virtual methods
.method public end()I
    .registers 2

    .line 16
    iget v0, p0, Lfx/java/records35/Records35$Range;->end:I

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

    .line 16
    invoke-direct {p0, p1}, Lfx/java/records35/Records35$Range;->$record$equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .registers 3

    .line 16
    iget v0, p0, Lfx/java/records35/Records35$Range;->start:I

    iget v1, p0, Lfx/java/records35/Records35$Range;->end:I

    invoke-static {v0, v1}, Lfx/java/records35/Records35$Range$0;->m(II)I

    move-result v0

    return v0
.end method

.method public length()I
    .registers 3

    .line 24
    iget v0, p0, Lfx/java/records35/Records35$Range;->end:I

    iget v1, p0, Lfx/java/records35/Records35$Range;->start:I

    sub-int/2addr v0, v1

    return v0
.end method

.method public start()I
    .registers 2

    .line 16
    iget v0, p0, Lfx/java/records35/Records35$Range;->start:I

    return v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 16
    invoke-direct {p0}, Lfx/java/records35/Records35$Range;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/records35/Records35$Range;

    const-string v2, "start;end"

    invoke-static {v0, v1, v2}, Lfx/java/records35/Records35$Range$1;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
