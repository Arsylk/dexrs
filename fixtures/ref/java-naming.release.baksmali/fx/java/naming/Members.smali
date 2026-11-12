.class public Lfx/java/naming/Members;
.super Ljava/lang/Object;
.source "Members.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Lfx/java/naming/Members$q;
    }
.end annotation


# instance fields
.field s:Ljava/lang/String;

.field t:Lfx/java/naming/ac;

.field th:Ljava/lang/Thread;


# direct methods
.method public constructor <init>(I)V
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 18
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 19
    new-instance v0, Lfx/java/naming/ac;

    invoke-direct {v0, p1}, Lfx/java/naming/ac;-><init>(I)V

    iput-object v0, p0, Lfx/java/naming/Members;->t:Lfx/java/naming/ac;

    .line 20
    new-instance v0, Ljava/lang/StringBuilder;

    const-string v1, "m"

    invoke-direct {v0, v1}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    invoke-virtual {v0, p1}, Ljava/lang/StringBuilder;->append(I)Ljava/lang/StringBuilder;

    invoke-virtual {v0}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p1

    iput-object p1, p0, Lfx/java/naming/Members;->s:Ljava/lang/String;

    const/4 p1, 0x0

    .line 21
    iput-object p1, p0, Lfx/java/naming/Members;->th:Ljava/lang/Thread;

    return-void
.end method


# virtual methods
.method public use()I
    .registers 3

    .line 25
    iget-object v0, p0, Lfx/java/naming/Members;->t:Lfx/java/naming/ac;

    invoke-virtual {v0}, Lfx/java/naming/ac;->run()V

    .line 26
    iget-object v0, p0, Lfx/java/naming/Members;->t:Lfx/java/naming/ac;

    iget v0, v0, Lfx/java/naming/ac;->count:I

    iget-object v1, p0, Lfx/java/naming/Members;->s:Ljava/lang/String;

    invoke-virtual {v1}, Ljava/lang/String;->length()I

    move-result v1

    add-int/2addr v0, v1

    iget-object p0, p0, Lfx/java/naming/Members;->th:Ljava/lang/Thread;

    if-nez p0, :cond_0

    const/4 p0, 0x0

    goto :goto_0

    :cond_0
    const/4 p0, 0x1

    :goto_0
    add-int/2addr v0, p0

    return v0
.end method
