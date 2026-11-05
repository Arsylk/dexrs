.class final Lfx/java/java17/Records$1MinMax;
.super Lcom/android/tools/r8/RecordTag;
.source "Records.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingMethod;
    value = Lfx/java/java17/Records;->localRecord(II)Ljava/lang/String;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x18
    name = "MinMax"
.end annotation


# instance fields
.field private final max:I

.field private final min:I


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 4

    instance-of v0, p1, Lfx/java/java17/Records$1MinMax;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Records$1MinMax;

    iget v0, p0, Lfx/java/java17/Records$1MinMax;->min:I

    iget v1, p1, Lfx/java/java17/Records$1MinMax;->min:I

    if-ne v0, v1, :cond_0

    iget v0, p0, Lfx/java/java17/Records$1MinMax;->max:I

    iget p1, p1, Lfx/java/java17/Records$1MinMax;->max:I

    if-ne v0, p1, :cond_0

    const/4 p1, 0x1

    return p1

    :cond_0
    const/4 p1, 0x0

    return p1
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 3

    iget v0, p0, Lfx/java/java17/Records$1MinMax;->min:I

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    iget v1, p0, Lfx/java/java17/Records$1MinMax;->max:I

    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v1

    filled-new-array {v0, v1}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method constructor <init>(II)V
    .registers 3
    .param p1, "min"    # I
    .param p2, "max"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "min",
            "max"
        }
    .end annotation

    .line 176
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V

    iput p1, p0, Lfx/java/java17/Records$1MinMax;->min:I

    iput p2, p0, Lfx/java/java17/Records$1MinMax;->max:I

    return-void
.end method


# virtual methods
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

    .line 176
    invoke-direct {p0, p1}, Lfx/java/java17/Records$1MinMax;->$record$equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .registers 3

    .line 176
    iget v0, p0, Lfx/java/java17/Records$1MinMax;->min:I

    iget v1, p0, Lfx/java/java17/Records$1MinMax;->max:I

    invoke-static {v0, v1}, Lfx/java/java17/Records$1MinMax$0;->m(II)I

    move-result v0

    return v0
.end method

.method public max()I
    .registers 2

    .line 176
    iget v0, p0, Lfx/java/java17/Records$1MinMax;->max:I

    return v0
.end method

.method public min()I
    .registers 2

    .line 176
    iget v0, p0, Lfx/java/java17/Records$1MinMax;->min:I

    return v0
.end method

.method spread()I
    .registers 3

    .line 178
    iget v0, p0, Lfx/java/java17/Records$1MinMax;->max:I

    iget v1, p0, Lfx/java/java17/Records$1MinMax;->min:I

    sub-int/2addr v0, v1

    return v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 176
    invoke-direct {p0}, Lfx/java/java17/Records$1MinMax;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/java17/Records$1MinMax;

    const-string v2, "min;max"

    invoke-static {v0, v1, v2}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
