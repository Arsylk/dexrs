.class public final Lfx/java/java17/Records$Empty;
.super Lcom/android/tools/r8/RecordTag;
.source "Records.java"

# interfaces
.implements Lfx/java/java17/Records$Sized;


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Records;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Empty"
.end annotation


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 3

    instance-of v0, p1, Lfx/java/java17/Records$Empty;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Records$Empty;

    const/4 p1, 0x1

    return p1

    :cond_0
    const/4 p1, 0x0

    return p1
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 2

    const/4 v0, 0x0

    new-array v0, v0, [Ljava/lang/Object;

    return-object v0
.end method

.method public constructor <init>()V
    .registers 1

    .line 104
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V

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

    .line 104
    invoke-direct {p0, p1}, Lfx/java/java17/Records$Empty;->$record$equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .registers 2

    .line 104
    const/4 v0, 0x0

    return v0
.end method

.method public size()I
    .registers 2

    .line 107
    const/4 v0, 0x0

    return v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 104
    invoke-direct {p0}, Lfx/java/java17/Records$Empty;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/java17/Records$Empty;

    const-string v2, ""

    invoke-static {v0, v1, v2}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
