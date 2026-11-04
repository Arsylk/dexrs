.class public final synthetic Lfx/java/inner/Inner$4;
.super Ljava/lang/Object;
.source "D8$$SyntheticClass"

# interfaces
.implements Ljava/util/function/Supplier;


# instance fields
.field public final synthetic f$0:Lfx/java/inner/Inner;


# direct methods
.method public synthetic constructor <init>(Lfx/java/inner/Inner;)V
    .registers 2

    .line 0
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput-object p1, p0, Lfx/java/inner/Inner$4;->f$0:Lfx/java/inner/Inner;

    return-void
.end method


# virtual methods
.method public final get()Ljava/lang/Object;
    .registers 1

    .line 0
    iget-object p0, p0, Lfx/java/inner/Inner$4;->f$0:Lfx/java/inner/Inner;

    invoke-static {p0}, Lfx/java/inner/Inner;->$r8$lambda$pWwDrkYHfGyrlfN24RQB2ctHp7Y(Lfx/java/inner/Inner;)I

    move-result p0

    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    return-object p0
.end method
