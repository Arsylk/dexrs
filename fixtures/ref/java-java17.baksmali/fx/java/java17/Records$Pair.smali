.class public final Lfx/java/java17/Records$Pair;
.super Lcom/android/tools/r8/RecordTag;
.source "Records.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Records;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Pair"
.end annotation

.annotation system Ldalvik/annotation/Signature;
    value = {
        "<A:",
        "Ljava/lang/Object;",
        "B:",
        "Ljava/lang/Object;",
        ">",
        "Lcom/android/tools/r8/RecordTag;"
    }
.end annotation


# instance fields
.field private final first:Ljava/lang/Object;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "TA;"
        }
    .end annotation
.end field

.field private final second:Ljava/lang/Object;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "TB;"
        }
    .end annotation
.end field


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 4

    instance-of v0, p1, Lfx/java/java17/Records$Pair;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Records$Pair;

    iget-object v0, p0, Lfx/java/java17/Records$Pair;->first:Ljava/lang/Object;

    iget-object v1, p1, Lfx/java/java17/Records$Pair;->first:Ljava/lang/Object;

    invoke-static {v0, v1}, Ljava/util/Objects;->equals(Ljava/lang/Object;Ljava/lang/Object;)Z

    move-result v0

    if-eqz v0, :cond_0

    iget-object v0, p0, Lfx/java/java17/Records$Pair;->second:Ljava/lang/Object;

    iget-object p1, p1, Lfx/java/java17/Records$Pair;->second:Ljava/lang/Object;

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

    iget-object v0, p0, Lfx/java/java17/Records$Pair;->first:Ljava/lang/Object;

    iget-object v1, p0, Lfx/java/java17/Records$Pair;->second:Ljava/lang/Object;

    filled-new-array {v0, v1}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method public constructor <init>(Ljava/lang/Object;Ljava/lang/Object;)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "first",
            "second"
        }
    .end annotation

    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(TA;TB;)V"
        }
    .end annotation

    .line 77
    .local p0, "this":Lfx/java/java17/Records$Pair;, "Lfx/java/java17/Records$Pair<TA;TB;>;"
    .local p1, "first":Ljava/lang/Object;, "TA;"
    .local p2, "second":Ljava/lang/Object;, "TB;"
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V

    iput-object p1, p0, Lfx/java/java17/Records$Pair;->first:Ljava/lang/Object;

    iput-object p2, p0, Lfx/java/java17/Records$Pair;->second:Ljava/lang/Object;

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

    .line 77
    .local p0, "this":Lfx/java/java17/Records$Pair;, "Lfx/java/java17/Records$Pair<TA;TB;>;"
    invoke-direct {p0, p1}, Lfx/java/java17/Records$Pair;->$record$equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public first()Ljava/lang/Object;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()TA;"
        }
    .end annotation

    .line 77
    .local p0, "this":Lfx/java/java17/Records$Pair;, "Lfx/java/java17/Records$Pair<TA;TB;>;"
    iget-object v0, p0, Lfx/java/java17/Records$Pair;->first:Ljava/lang/Object;

    return-object v0
.end method

.method public final hashCode()I
    .registers 3

    .line 77
    .local p0, "this":Lfx/java/java17/Records$Pair;, "Lfx/java/java17/Records$Pair<TA;TB;>;"
    iget-object v0, p0, Lfx/java/java17/Records$Pair;->first:Ljava/lang/Object;

    iget-object v1, p0, Lfx/java/java17/Records$Pair;->second:Ljava/lang/Object;

    invoke-static {v0, v1}, Lfx/java/java17/Expr$Add$1;->m(Ljava/lang/Object;Ljava/lang/Object;)I

    move-result v0

    return v0
.end method

.method public second()Ljava/lang/Object;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()TB;"
        }
    .end annotation

    .line 77
    .local p0, "this":Lfx/java/java17/Records$Pair;, "Lfx/java/java17/Records$Pair<TA;TB;>;"
    iget-object v0, p0, Lfx/java/java17/Records$Pair;->second:Ljava/lang/Object;

    return-object v0
.end method

.method public swap()Lfx/java/java17/Records$Pair;
    .registers 4
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Lfx/java/java17/Records$Pair<",
            "TB;TA;>;"
        }
    .end annotation

    .line 79
    .local p0, "this":Lfx/java/java17/Records$Pair;, "Lfx/java/java17/Records$Pair<TA;TB;>;"
    new-instance v0, Lfx/java/java17/Records$Pair;

    iget-object v1, p0, Lfx/java/java17/Records$Pair;->second:Ljava/lang/Object;

    iget-object v2, p0, Lfx/java/java17/Records$Pair;->first:Ljava/lang/Object;

    invoke-direct {v0, v1, v2}, Lfx/java/java17/Records$Pair;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V

    return-object v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 77
    .local p0, "this":Lfx/java/java17/Records$Pair;, "Lfx/java/java17/Records$Pair<TA;TB;>;"
    invoke-direct {p0}, Lfx/java/java17/Records$Pair;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/java17/Records$Pair;

    const-string v2, "first;second"

    invoke-static {v0, v1, v2}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
