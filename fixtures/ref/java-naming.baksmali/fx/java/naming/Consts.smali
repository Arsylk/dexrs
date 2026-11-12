.class interface abstract Lfx/java/naming/Consts;
.super Ljava/lang/Object;
.source "Fields.java"


# static fields
.field public static final e:Ljava/lang/String;


# direct methods
.method static constructor <clinit>()V
    .registers 2

    .line 54
    new-instance v0, Ljava/lang/String;

    const-string v1, "I.e"

    invoke-direct {v0, v1}, Ljava/lang/String;-><init>(Ljava/lang/String;)V

    sput-object v0, Lfx/java/naming/Consts;->e:Ljava/lang/String;

    return-void
.end method
