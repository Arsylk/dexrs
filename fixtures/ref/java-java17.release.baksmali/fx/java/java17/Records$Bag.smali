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

    iget-object p0, p0, Lfx/java/java17/Records$Bag;->items:[I

    iget-object p1, p1, Lfx/java/java17/Records$Bag;->items:[I

    invoke-static {p0, p1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result p0

    if-eqz p0, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 1

    iget-object p0, p0, Lfx/java/java17/Records$Bag;->items:[I

    filled-new-array {p0}, [Ljava/lang/Object;

    move-result-object p0

    return-object p0
.end method

.method public constructor <init>([I)V
    .registers 2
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
    .registers 2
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

    move-result p0

    return p0
.end method

.method public final hashCode()I
    .registers 1

    .line 84
    iget-object p0, p0, Lfx/java/java17/Records$Bag;->items:[I

    invoke-static {p0}, Lfx/java/java17/Expr$Add$0;->m(Ljava/lang/Object;)I

    move-result p0

    return p0
.end method

.method public items()[I
    .registers 1

    .line 84
    iget-object p0, p0, Lfx/java/java17/Records$Bag;->items:[I

    return-object p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 84
    invoke-direct {p0}, Lfx/java/java17/Records$Bag;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object p0

    const-class v0, Lfx/java/java17/Records$Bag;

    const-string v1, "items"

    invoke-static {p0, v0, v1}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public total()I
    .registers 5

    .line 87
    iget-object p0, p0, Lfx/java/java17/Records$Bag;->items:[I

    array-length v0, p0

    const/4 v1, 0x0

    move v2, v1

    :goto_0
    if-ge v1, v0, :cond_0

    aget v3, p0, v1

    add-int/2addr v2, v3

    add-int/lit8 v1, v1, 0x1

    goto :goto_0

    :cond_0
    return v2
.end method
