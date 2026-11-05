.class public final Lfx/java/java17/Records$Name;
.super Lcom/android/tools/r8/RecordTag;
.source "Records.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Records;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Name"
.end annotation


# instance fields
.field private final first:Ljava/lang/String;

.field private final last:Ljava/lang/String;


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 4

    instance-of v0, p1, Lfx/java/java17/Records$Name;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Records$Name;

    iget-object v0, p0, Lfx/java/java17/Records$Name;->first:Ljava/lang/String;

    iget-object v1, p1, Lfx/java/java17/Records$Name;->first:Ljava/lang/String;

    invoke-static {v0, v1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    iget-object v0, p0, Lfx/java/java17/Records$Name;->last:Ljava/lang/String;

    iget-object p1, p1, Lfx/java/java17/Records$Name;->last:Ljava/lang/String;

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
    .registers 3

    iget-object v0, p0, Lfx/java/java17/Records$Name;->first:Ljava/lang/String;

    iget-object v1, p0, Lfx/java/java17/Records$Name;->last:Ljava/lang/String;

    filled-new-array {v0, v1}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public constructor <init>(Ljava/lang/String;Ljava/lang/String;)V
    .registers 5
    .param p1, "first"    # Ljava/lang/String;
    .param p2, "last"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "first",
            "last"
        }
    .end annotation

    .line 65
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V

    .line 66
    const-string v0, ""

    if-nez p1, :cond_0

    move-object v1, v0

    goto :goto_0

    :cond_0
    invoke-virtual {p1}, Ljava/lang/String;->trim()Ljava/lang/String;

    move-result-object v1

    :goto_0
    iput-object v1, p0, Lfx/java/java17/Records$Name;->first:Ljava/lang/String;

    .line 67
    if-nez p2, :cond_1

    goto :goto_1

    :cond_1
    invoke-virtual {p2}, Ljava/lang/String;->trim()Ljava/lang/String;

    move-result-object v0

    :goto_1
    iput-object v0, p0, Lfx/java/java17/Records$Name;->last:Ljava/lang/String;

    .line 68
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

    .line 64
    invoke-direct {p0, p1}, Lfx/java/java17/Records$Name;->$record$equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public first()Ljava/lang/String;
    .registers 2

    .line 64
    iget-object v0, p0, Lfx/java/java17/Records$Name;->first:Ljava/lang/String;

    return-object v0
.end method

.method public final hashCode()I
    .registers 3

    .line 64
    iget-object v0, p0, Lfx/java/java17/Records$Name;->first:Ljava/lang/String;

    iget-object v1, p0, Lfx/java/java17/Records$Name;->last:Ljava/lang/String;

    invoke-static {v0, v1}, Lfx/java/java17/Expr$Add$1;->m(Ljava/lang/Object;Ljava/lang/Object;)I

    move-result v0

    return v0
.end method

.method public last()Ljava/lang/String;
    .registers 3

    .line 72
    iget-object v0, p0, Lfx/java/java17/Records$Name;->last:Ljava/lang/String;

    sget-object v1, Ljava/util/Locale;->ROOT:Ljava/util/Locale;

    invoke-virtual {v0, v1}, Ljava/lang/String;->toUpperCase(Ljava/util/Locale;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 64
    invoke-direct {p0}, Lfx/java/java17/Records$Name;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/java17/Records$Name;

    const-string v2, "first;last"

    invoke-static {v0, v1, v2}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
