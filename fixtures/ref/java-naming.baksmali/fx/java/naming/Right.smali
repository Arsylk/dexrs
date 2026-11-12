.class interface abstract Lfx/java/naming/Right;
.super Ljava/lang/Object;
.source "Fields.java"


# static fields
.field public static final h:Ljava/lang/String;


# direct methods
.method static constructor <clinit>()V
    .registers 2

    .line 71
    new-instance v0, Ljava/lang/String;

    const-string v1, "R.h"

    invoke-direct {v0, v1}, Ljava/lang/String;-><init>(Ljava/lang/String;)V

    sput-object v0, Lfx/java/naming/Right;->h:Ljava/lang/String;

    return-void
.end method
