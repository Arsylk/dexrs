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

    iget p0, p0, Lfx/java/records35/Records35$Range;->end:I

    iget p1, p1, Lfx/java/records35/Records35$Range;->end:I

    if-ne p0, p1, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 2

    iget v0, p0, Lfx/java/records35/Records35$Range;->start:I

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    iget p0, p0, Lfx/java/records35/Records35$Range;->end:I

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
            "start",
            "end"
        }
    .end annotation

    .line 17
    invoke-direct {p0}, Ljava/lang/Record;-><init>()V

    if-lt p2, p1, :cond_0

    iput p1, p0, Lfx/java/records35/Records35$Range;->start:I

    iput p2, p0, Lfx/java/records35/Records35$Range;->end:I

    return-void

    .line 19
    :cond_0
    new-instance p0, Ljava/lang/IllegalArgumentException;

    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "end < start: "

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p2}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    const-string p2, " < "

    invoke-virtual {v0, p2}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p1

    invoke-direct {p0, p1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw p0
.end method


# virtual methods
.method public end()I
    .registers 1

    .line 16
    iget p0, p0, Lfx/java/records35/Records35$Range;->end:I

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

    .line 16
    invoke-direct {p0, p1}, Lfx/java/records35/Records35$Range;->$record$equals(Ljava/lang/Object;)Z

    move-result p0

    return p0
.end method

.method public final hashCode()I
    .registers 2

    .line 16
    iget v0, p0, Lfx/java/records35/Records35$Range;->start:I

    iget p0, p0, Lfx/java/records35/Records35$Range;->end:I

    invoke-static {v0, p0}, Lfx/java/records35/Records35$Range$0;->m(II)I

    move-result p0

    return p0
.end method

.method public length()I
    .registers 2

    .line 24
    iget v0, p0, Lfx/java/records35/Records35$Range;->end:I

    iget p0, p0, Lfx/java/records35/Records35$Range;->start:I

    sub-int/2addr v0, p0

    return v0
.end method

.method public start()I
    .registers 1

    .line 16
    iget p0, p0, Lfx/java/records35/Records35$Range;->start:I

    return p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 16
    invoke-direct {p0}, Lfx/java/records35/Records35$Range;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object p0

    const-class v0, Lfx/java/records35/Records35$Range;

    const-string v1, "start;end"

    invoke-static {p0, v0, v1}, Lfx/java/records35/Records35$Range$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
