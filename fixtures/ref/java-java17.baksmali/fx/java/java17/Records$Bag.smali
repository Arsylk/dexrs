.class public final Lfx/java/java17/Records$Bag;
.super Lcom/android/tools/r8/RecordTag;
.source "Records.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Records;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Bag"
.end annotation


# instance fields
.field private final items:[I


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 3

    instance-of v0, p1, Lfx/java/java17/Records$Bag;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Records$Bag;

    iget-object v0, p0, Lfx/java/java17/Records$Bag;->items:[I

    iget-object p1, p1, Lfx/java/java17/Records$Bag;->items:[I

    invoke-static {v0, p1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p1

    if-eqz p1, :cond_0

    const/4 p1, 0x1

    return p1

    :cond_0
    const/4 p1, 0x0

    return p1
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 2

    iget-object v0, p0, Lfx/java/java17/Records$Bag;->items:[I

    filled-new-array {v0}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public constructor <init>([I)V
    .registers 2
    .param p1, "items"    # [I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "items"
        }
    .end annotation

    .line 84
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V

    iput-object p1, p0, Lfx/java/java17/Records$Bag;->items:[I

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

    .line 84
    invoke-direct {p0, p1}, Lfx/java/java17/Records$Bag;->$record$equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .registers 2

    .line 84
    iget-object v0, p0, Lfx/java/java17/Records$Bag;->items:[I

    invoke-static {v0}, Lfx/java/java17/Expr$Neg$0;->m(Ljava/lang/Object;)I

    move-result v0

    return v0
.end method

.method public items()[I
    .registers 2

    .line 84
    iget-object v0, p0, Lfx/java/java17/Records$Bag;->items:[I

    return-object v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 84
    invoke-direct {p0}, Lfx/java/java17/Records$Bag;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/java17/Records$Bag;

    const-string v2, "items"

    invoke-static {v0, v1, v2}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public total()I
    .registers 6

    .line 86
    const/4 v0, 0x0

    .line 87
    .local v0, "sum":I
    iget-object v1, p0, Lfx/java/java17/Records$Bag;->items:[I

    array-length v2, v1

    const/4 v3, 0x0

    :goto_0
    if-ge v3, v2, :cond_0

    aget v4, v1, v3

    .line 88
    .local v4, "item":I
    add-int/2addr v0, v4

    .line 87
    .end local v4    # "item":I
    add-int/lit8 v3, v3, 0x1

    goto :goto_0

    .line 90
    :cond_0
    return v0
.end method
