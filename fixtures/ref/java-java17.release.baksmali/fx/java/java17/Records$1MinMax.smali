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

    iget p0, p0, Lfx/java/java17/Records$1MinMax;->max:I

    iget p1, p1, Lfx/java/java17/Records$1MinMax;->max:I

    if-ne p0, p1, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 2

    iget v0, p0, Lfx/java/java17/Records$1MinMax;->min:I

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    iget p0, p0, Lfx/java/java17/Records$1MinMax;->max:I

    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    filled-new-array {v0, p0}, [Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method constructor <init>(II)V
    .registers 3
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
    .registers 2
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

    move-result p0

    return p0
.end method

.method public final hashCode()I
    .registers 2

    .line 176
    iget v0, p0, Lfx/java/java17/Records$1MinMax;->min:I

    iget p0, p0, Lfx/java/java17/Records$1MinMax;->max:I

    invoke-static {v0, p0}, Lfx/java/java17/Expr$Add$0;->m(II)I

    move-result p0

    return p0
.end method

.method public max()I
    .registers 1

    .line 176
    iget p0, p0, Lfx/java/java17/Records$1MinMax;->max:I

    return p0
.end method

.method public min()I
    .registers 1

    .line 176
    iget p0, p0, Lfx/java/java17/Records$1MinMax;->min:I

    return p0
.end method

.method spread()I
    .registers 2

    .line 178
    iget v0, p0, Lfx/java/java17/Records$1MinMax;->max:I

    iget p0, p0, Lfx/java/java17/Records$1MinMax;->min:I

    sub-int/2addr v0, p0

    return v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 176
    invoke-direct {p0}, Lfx/java/java17/Records$1MinMax;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object p0

    const-class v0, Lfx/java/java17/Records$1MinMax;

    const-string v1, "min;max"

    invoke-static {p0, v0, v1}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method
